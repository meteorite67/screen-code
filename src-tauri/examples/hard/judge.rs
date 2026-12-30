//! Is the information still in the photo at all?
//!
//! The judge knows what no reader can know: where exactly the code is, how it
//! is bent, what the lens did and how white and black look at every spot. If
//! even that does not give the text back, nobody should be blamed for it.

use image::{imageops, GrayImage, Luma};
use zxingcpp::{BarcodeFormat, Binarizer, ImageFormat, ImageView, TextMode};

use crate::chance::Chance;
use crate::label::is_barcode;
use crate::photo::{light_of, Photo, Scene};

/// Samples for each square of the code.
const FINE: usize = 4;
/// White and black must differ by this many of the 255 levels, on top of the
/// noise, or the spot counts as lost.
const LEAST_CONTRAST: f32 = 7.0;

pub struct Verdict {
    pub possible: bool,
    /// How much of the code is lost to glare and damage.
    pub lost: f32,
    /// Pixels for each square, as in the photo.
    pub square: f32,
}

/// The code, laid flat: how light each sample is (0 to 1) and how far it can
/// be trusted (0 is lost).
struct Flat {
    width: usize,
    height: usize,
    light: Vec<f32>,
    trust: Vec<f32>,
}

pub fn judge(scene: &Scene, photo: &Photo) -> Verdict {
    let print = &scene.print;
    let flat = lay_flat(scene, photo);
    let lost = flat.trust.iter().filter(|trust| **trust == 0.0).count() as f32 / flat.trust.len() as f32;
    let middle = scene.camera.seen_at(&scene.shape, 0.0, 0.0);
    let right = scene.camera.seen_at(&scene.shape, 1.0, 0.0);
    let down = scene.camera.seen_at(&scene.shape, 0.0, 1.0);
    let steps = [right.0 - middle.0, right.1 - middle.1, down.0 - middle.0, down.1 - middle.1];
    let square = steps[0].hypot(steps[1]);
    let spread = spread_on_label(&photo.spread, steps);
    // An ordinary reader can be lucky where the rules below are strict.
    let easy = reads(&imageops::grayscale(&photo.picture), print.format, &print.text);
    let possible = easy || if is_barcode(print.format) {
        let line = along_bars(&flat);
        [0, 20, 80].into_iter().any(|rounds| {
            let sharp = undo_blur(&line, &spread, rounds);
            // Too much light makes bars thinner, too little makes them thicker.
            [0.5, 0.35, 0.65, 0.8].into_iter().any(|limit| reads(&bars(&sharp, limit), print.format, &print.text))
        })
    } else {
        [0, 25].into_iter().any(|rounds| {
            let mut chance = Chance::new(scene.seed);
            let sharp = undo_blur(&flat, &spread, rounds);
            // One lucky try is not enough.
            (0..3).filter(|_| reads(&repaired(scene, &sharp, &mut chance), print.format, &print.text)).count() >= 2
        })
    };
    Verdict { possible, lost, square }
}

fn lay_flat(scene: &Scene, photo: &Photo) -> Flat {
    let size = scene.print.size;
    let (width, height) = (size.0 as usize * FINE, (size.1 as usize).max(1) * FINE);
    let photo_width = photo.picture.width() as usize;
    // The noise in white paper, in levels of the picture; JPEG adds its own.
    let noise = 255.0 * 0.45 * (scene.exposure / scene.electrons).sqrt() + 2.0;
    let (mut light, mut trust) = (Vec::new(), Vec::new());
    for i in 0..width * height {
        let u = ((i % width) as f32 + 0.5) / FINE as f32 - size.0 / 2.0;
        let v = ((i / width) as f32 + 0.5) / FINE as f32 - size.1 / 2.0;
        let (x, y) = scene.camera.seen_at(&scene.shape, u, v);
        let outside = x < 1.0 || y < 1.0 || x >= photo.picture.width() as f32 - 2.0 || y >= photo.picture.height() as f32 - 2.0;
        if outside {
            light.push(0.5);
            trust.push(0.0);
            continue;
        }
        let level = between(x, y, |x, y| photo.picture.get_pixel(x as u32, y as u32).0.iter().map(|v| *v as f32).sum::<f32>() / 765.0);
        let white = between(x, y, |x, y| photo.white[y * photo_width + x]);
        let black = between(x, y, |x, y| photo.black[y * photo_width + x]);
        let contrast = (white - black) * 255.0;
        let [level, white, black] = [level, white, black].map(|level| light_of(level, scene.contrast));
        light.push(((level - black) / (white - black).max(1e-4)).clamp(0.0, 1.0));
        trust.push(if contrast > LEAST_CONTRAST + noise { (contrast / noise).powi(2) } else { 0.0 });
    }
    Flat { width, height, light, trust }
}

/// The value between four pixels.
fn between(x: f32, y: f32, at: impl Fn(usize, usize) -> f32) -> f32 {
    let (left, top) = (x as usize, y as usize);
    let (right, down) = (x.fract(), y.fract());
    let row = |y: usize| at(left, y) * (1.0 - right) + at(left + 1, y) * right;
    row(top) * (1.0 - down) + row(top + 1) * down
}

/// A barcode says the same all along its bars, so one clean spot is enough.
fn along_bars(flat: &Flat) -> Flat {
    let (mut light, mut trust) = (Vec::new(), Vec::new());
    for x in 0..flat.width {
        let column = || (0..flat.height).map(|y| y * flat.width + x);
        let sum: f32 = column().map(|i| flat.trust[i]).sum();
        let clean = column().filter(|&i| flat.trust[i] > 0.0).count();
        let enough = clean >= FINE;
        light.push(if enough { column().map(|i| flat.light[i] * flat.trust[i]).sum::<f32>() / sum } else { 0.5 });
        trust.push(if enough { 1.0 } else { 0.0 });
    }
    // A gap much narrower than a bar hides nothing: both sides of it look the same.
    for x in 1..flat.width.saturating_sub(1) {
        if trust[x] == 0.0 && trust[x - 1] == 1.0 && trust[x + 1] == 1.0 {
            (light[x], trust[x]) = ((light[x - 1] + light[x + 1]) / 2.0, 1.0);
        }
    }
    Flat { width: flat.width, height: 1, light, trust }
}

/// The blur of the lens, in samples on the flat label.
fn spread_on_label(spread: &[(i32, i32, f32)], [a, b, c, d]: [f32; 4]) -> Vec<(i32, i32, f32)> {
    let whole = a * d - b * c;
    let mut result = std::collections::BTreeMap::new();
    for &(x, y, share) in spread {
        for part in 0..9 {
            let (x, y) = (x as f32 + (part % 3 - 1) as f32 / 3.0, y as f32 + (part / 3 - 1) as f32 / 3.0);
            let (u, v) = ((d * x - c * y) / whole, (a * y - b * x) / whole);
            *result.entry(((u * FINE as f32).round() as i32, (v * FINE as f32).round() as i32)).or_insert(0.0) += share / 9.0;
        }
    }
    result.into_iter().map(|((u, v), share)| (u, v, share)).collect()
}

/// Undoes a known blur step by step (Richardson and Lucy's method), leaving out
/// the lost spots.
fn undo_blur(flat: &Flat, spread: &[(i32, i32, f32)], rounds: usize) -> Flat {
    // On a single line, blur along the bars does not matter.
    let spread: Vec<_> = spread.iter().map(|&(u, v, share)| (u, if flat.height == 1 { 0 } else { v }, share)).collect();
    let known: Vec<f32> = flat.trust.iter().map(|trust| if *trust > 0.0 { 1.0 } else { 0.0 }).collect();
    let blurred = |from: &[f32], way: i32| -> Vec<f32> {
        (0..from.len())
            .map(|i| {
                let (x, y) = ((i % flat.width) as i32, (i / flat.width) as i32);
                let at = |u: i32, v: i32| from[(y + v * way).clamp(0, flat.height as i32 - 1) as usize * flat.width + (x + u * way).clamp(0, flat.width as i32 - 1) as usize];
                spread.iter().map(|&(u, v, share)| at(u, v) * share).sum()
            })
            .collect()
    };
    let weight = blurred(&known, -1);
    let mut guess = if rounds == 0 { flat.light.clone() } else { vec![0.5; flat.light.len()] };
    for _ in 0..rounds {
        let expected = blurred(&guess, 1);
        let ratio: Vec<f32> = (0..guess.len()).map(|i| known[i] * (flat.light[i] + 0.02) / (expected[i] + 0.02)).collect();
        for (i, better) in blurred(&ratio, -1).into_iter().enumerate() {
            if weight[i] > 0.05 {
                guess[i] = (guess[i] * better / weight[i]).clamp(0.0, 1.0);
            }
        }
    }
    Flat { width: flat.width, height: flat.height, light: guess, trust: flat.trust.clone() }
}

fn bars(line: &Flat, limit: f32) -> GrayImage {
    let quiet = 12 * FINE;
    let picture = GrayImage::from_fn((line.width + 2 * quiet) as u32, 60, |x, _| {
        let x = (x as usize).checked_sub(quiet).filter(|x| *x < line.width);
        Luma([x.map_or(255, |x| (line.light[x] * 255.0) as u8)])
    });
    let mut picture = imageops::resize(&picture, picture.width() * 4, picture.height(), imageops::FilterType::CatmullRom);
    for Luma([level]) in picture.pixels_mut() {
        *level = if *level as f32 > limit * 255.0 { 255 } else { 0 };
    }
    picture
}

/// The squares as they can still be told apart. What is known to be lost costs
/// error correction half as much as what is wrong, so half of the lost patches
/// are put right. The fixed patterns say nothing, so they are put right too.
fn repaired(scene: &Scene, flat: &Flat, chance: &mut Chance) -> GrayImage {
    let squares = &scene.print.squares;
    let luck = chance.next();
    let seen = GrayImage::from_fn(squares.width(), squares.height(), |x, y| {
        let truth = *squares.get_pixel(x, y);
        if is_fixed(scene.print.format, squares.dimensions(), x, y) {
            return truth;
        }
        let (u, v) = (x as f32 + 0.5 - squares.width() as f32 / 2.0, y as f32 + 0.5 - squares.height() as f32 / 2.0);
        // Nobody can tell that a scratch is not part of the code.
        if let Some(scratch) = scene.scratches.iter().find(|scratch| scratch.covers(u, v)) {
            return Luma([if scratch.dark { 0 } else { 255 }]);
        }
        let samples = || [(1, 1), (2, 1), (1, 2), (2, 2)].map(|(dx, dy)| (y as usize * FINE + dy) * flat.width + x as usize * FINE + dx);
        let known = samples().into_iter().filter(|&i| flat.trust[i] > 0.0);
        let (count, sum) = known.fold((0, 0.0), |(count, sum), i| (count + 1, sum + flat.light[i]));
        if count >= 2 {
            return Luma([if sum / count as f32 > 0.5 { 255 } else { 0 }]);
        }
        // Lost: whole patches of about one code word are right or left to luck.
        let patch = crate::chance::mix(luck ^ ((x / 2) as u64) << 20 ^ (y / 4) as u64);
        if patch.is_multiple_of(2) { truth } else { Luma([if chance_at(luck, x, y) { 255 } else { 0 }]) }
    });
    let border = 4;
    let mut picture = GrayImage::from_pixel(seen.width() + 2 * border, seen.height() + 2 * border, Luma([255]));
    imageops::replace(&mut picture, &seen, border as i64, border as i64);
    imageops::resize(&picture, picture.width() * 4, picture.height() * 4, imageops::FilterType::Nearest)
}

fn chance_at(luck: u64, x: u32, y: u32) -> bool {
    crate::chance::mix(luck ^ (x as u64) << 32 ^ y as u64).is_multiple_of(2)
}

/// Squares that are the same in every code of this size.
fn is_fixed(format: BarcodeFormat, (width, height): (u32, u32), x: u32, y: u32) -> bool {
    let (from_right, from_bottom) = (width - 1 - x, height - 1 - y);
    match format {
        BarcodeFormat::QRCode => (x < 8 && y < 8) || (from_right < 8 && y < 8) || (x < 8 && from_bottom < 8) || x == 6 || y == 6,
        BarcodeFormat::DataMatrix => x == 0 || y == 0 || from_right == 0 || from_bottom == 0,
        BarcodeFormat::Aztec => x.abs_diff(width / 2) <= 5 && y.abs_diff(height / 2) <= 5,
        BarcodeFormat::PDF417 => x < 17 || from_right < 18,
        _ => false,
    }
}

fn reads(picture: &GrayImage, format: BarcodeFormat, text: &str) -> bool {
    [Binarizer::LocalAverage, Binarizer::GlobalHistogram].into_iter().any(|limit| {
        let view = ImageView::from_slice(picture.as_raw(), picture.width(), picture.height(), ImageFormat::Lum).expect("a view");
        let codes = zxingcpp::read().formats([format]).binarizer(limit).text_mode(TextMode::Plain).from(view).unwrap_or_default();
        codes.iter().any(|code| code.is_valid() && code.text().trim_start_matches('0') == text.trim_start_matches('0'))
    })
}
