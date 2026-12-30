//! Taking the photo: light, lens, sensor and the camera's own processing.

use image::{codecs::jpeg::JpegEncoder, Rgb, RgbImage};

use crate::chance::{hills, Chance};
use crate::label::{Print, DOTS};
use crate::scene::{look, Camera, Fold, Lamp, Scratch, Shape};

pub struct Scene {
    pub print: Print,
    pub shape: Shape,
    pub camera: Camera,
    pub lamps: Vec<Lamp>,
    /// Small dents in a film over the label.
    pub ripples: Vec<[f32; 4]>,
    pub scratches: Vec<Scratch>,
    /// Folds where the ink has cracked, and how wide.
    pub cracks: Vec<(Fold, f32)>,
    /// How much of a lamp the paper mirrors, compared to the ink. Shiny film
    /// mirrors the same everywhere; on plain paper mostly the ink shines.
    pub paper_shine: f32,
    /// How much the light changes across the photo, and in which direction.
    pub uneven: (f32, f32),
    /// A soft shadow: its edge, how dark it is.
    pub shadow: Option<(Fold, f32)>,
    pub room: Rgb<u8>,
    /// The lens: size of the blur of a point out of focus, and the movement.
    pub defocus: f32,
    pub motion: (f32, f32),
    /// How bright white paper is: 1 is as bright as the sensor can tell.
    pub exposure: f32,
    /// How many electrons white paper gives. Fewer means more noise.
    pub electrons: f32,
    pub contrast: f32,
    pub sharpening: f32,
    pub tint: [f32; 3],
    pub quality: u8,
    pub seed: u64,
}

pub struct Photo {
    pub picture: RgbImage,
    pub jpeg: Vec<u8>,
    /// The same view of an all-white and an all-black code, without noise.
    pub white: Vec<f32>,
    pub black: Vec<f32>,
    /// What the lens makes of one point: right, down, share.
    pub spread: Vec<(i32, i32, f32)>,
}

/// Red, green, blue, and the brightness if the code were white, or black.
type Light = [f32; 5];

pub fn take(scene: &Scene) -> Photo {
    let (width, height) = (scene.camera.width as usize, scene.camera.height as usize);
    let light: Vec<Light> = (0..width * height).map(|i| light_at(scene, i % width, i / width)).collect();
    let spread = lens(scene.defocus, scene.motion);
    let light = spread_out(&light, width, height, &spread);

    let mut chance = Chance::new(scene.seed);
    let read_noise = 0.6 / scene.electrons.sqrt() * 0.3;
    let mut noise: Vec<[f32; 3]> = light.iter().map(|_| std::array::from_fn(|_| chance.bell())).collect();
    // The camera's own noise removal leaves soft grains rather than single dots.
    for i in 1..noise.len() {
        noise[i] = std::array::from_fn(|c| (noise[i][c] + 0.6 * noise[i - 1][c]) / 1.17);
    }
    let levels: Vec<[f32; 3]> = light
        .iter()
        .zip(&noise)
        .map(|(light, noise)| {
            std::array::from_fn(|c| {
                let level = light[c] * scene.exposure * scene.tint[c];
                let noisy = level + noise[c] * ((level * scene.exposure / scene.electrons).sqrt() + read_noise * scene.exposure);
                tone(noisy, scene.contrast)
            })
        })
        .collect();
    let sharp = sharpen(&levels, width, height, scene.sharpening);
    let picture = RgbImage::from_fn(width as u32, height as u32, |x, y| {
        Rgb(sharp[y as usize * width + x as usize].map(|level| (level * 255.0).round().clamp(0.0, 255.0) as u8))
    });
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, scene.quality).encode_image(&picture).expect("jpeg");
    let picture = image::load_from_memory(&jpeg).expect("the same jpeg").to_rgb8();
    let clean = |channel: usize| light.iter().map(|light| tone(light[channel] * scene.exposure, scene.contrast)).collect();
    Photo { picture, jpeg, white: clean(3), black: clean(4), spread }
}

/// From light to the level in the picture. The sensor cannot tell apart what is
/// brighter than 1, which is why strong glare is lost for good.
fn tone(light: f32, contrast: f32) -> f32 {
    let light = light.clamp(0.0, 1.0);
    let level = if light < 0.0031 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
    let curved = level * level * (3.0 - 2.0 * level);
    level + (curved - level) * contrast
}

/// The other way around.
pub fn light_of(level: f32, contrast: f32) -> f32 {
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let middle = (low + high) / 2.0;
        if tone(middle, contrast) < level {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low + high) / 2.0
}

fn linear(colour: Rgb<u8>) -> [f32; 3] {
    colour.0.map(|v| (v as f32 / 255.0).powf(2.2))
}

/// The light that reaches one pixel, averaged over a few points in it.
fn light_at(scene: &Scene, x: usize, y: usize) -> Light {
    let points = 3;
    let mut sum = [0.0; 5];
    for i in 0..points * points {
        let (dx, dy) = ((i % points) as f32 + 0.5, (i / points) as f32 + 0.5);
        let light = light_from(scene, x as f32 + dx / points as f32 - 0.5, y as f32 + dy / points as f32 - 0.5);
        for (sum, light) in sum.iter_mut().zip(light) {
            *sum += light / (points * points) as f32;
        }
    }
    sum
}

fn light_from(scene: &Scene, x: f32, y: f32) -> Light {
    let (width, height) = (scene.camera.width as f32, scene.camera.height as f32);
    let print = &scene.print;
    let from_middle = ((x / width - 0.5) * scene.uneven.1.cos() + (y / height - 0.5) * scene.uneven.1.sin()) * 2.0;
    let mut daylight = (1.0 + scene.uneven.0 * from_middle).max(0.1);

    let seen = look(&scene.camera, &scene.shape, &scene.ripples, x, y).and_then(|seen| {
        let (dot_x, dot_y) = (print.middle.0 + seen.u * DOTS as f32, print.middle.1 + seen.v * DOTS as f32);
        let inside = dot_x >= 0.0 && dot_y >= 0.0 && dot_x < print.picture.width() as f32 && dot_y < print.picture.height() as f32;
        inside.then(|| (seen, *print.picture.get_pixel(dot_x as u32, dot_y as u32)))
    });
    let Some((seen, colour)) = seen else {
        // The room behind, far out of focus.
        let patches = 0.35 + 1.1 * hills(scene.seed, x / width * 4.0, y / width * 4.0);
        let room = linear(scene.room).map(|v| v * patches * daylight);
        let bright = room.iter().sum::<f32>() / 3.0;
        return [room[0], room[1], room[2], bright, bright];
    };

    if let Some((edge, dark)) = &scene.shadow {
        daylight *= 1.0 - dark / (1.0 + (-edge.distance(seen.u, seen.v) / edge.round).exp());
    }
    // Light from above and a little from the left, so that bends show.
    let facing = (-0.25 * seen.normal[0] - 0.35 * seen.normal[1] + 0.9 * seen.normal[2]).max(0.0);
    daylight *= 0.45 + 0.55 * facing / 0.9;

    let paper = linear(print.paper);
    let ink = linear(print.ink);
    let mut colour = linear(colour);
    let (mut white, mut black) = (average(paper), average(ink));
    let bare = scene.scratches.iter().any(|scratch| !scratch.dark && scratch.covers(seen.u, seen.v))
        || scene.cracks.iter().any(|(fold, wide)| {
            let along = (seen.u - fold.at.0) * fold.angle.cos() + (seen.v - fold.at.1) * fold.angle.sin();
            fold.distance(seen.u, seen.v).abs() < wide * (hills(scene.seed, along / 2.0, 7.0) * 1.2 - 0.2)
        });
    let dirty = scene.scratches.iter().any(|scratch| scratch.dark && scratch.covers(seen.u, seen.v));
    if bare || dirty {
        colour = if bare { paper.map(|v| v * 0.95) } else { ink };
        (white, black) = (average(colour), average(colour));
    }

    let glare: f32 = scene.lamps.iter().map(|lamp| lamp.light(seen.mirrored)).sum();
    // Print is never perfectly smooth, which shows as grain in the glare.
    let glare = glare * (0.88 + 0.24 * hills(scene.seed ^ 1, seen.u * 1.7, seen.v * 1.7));
    let brightness = average(colour);
    let papery = ((brightness - average(ink)) / (average(paper) - average(ink))).clamp(0.0, 1.0);
    let shine = |papery: f32| glare * (1.0 + (scene.paper_shine - 1.0) * papery);
    let light = colour.map(|v| v * daylight + shine(papery));
    let whole = |level: f32, papery: f32| level * daylight + shine(papery);
    let (white, black) = if bare || dirty { (whole(white, papery), whole(black, papery)) } else { (whole(white, 1.0), whole(black, 0.0)) };
    [light[0], light[1], light[2], white, black]
}

fn average(colour: [f32; 3]) -> f32 {
    (colour[0] + colour[1] + colour[2]) / 3.0
}

/// Where the light of one point ends up: a disc if out of focus, drawn along
/// the movement, and never sharper than a real lens.
fn lens(defocus: f32, (moved, direction): (f32, f32)) -> Vec<(i32, i32, f32)> {
    let reach = (defocus / 2.0 + moved / 2.0 + 2.5).ceil() as i32;
    let side = (2 * reach + 1) as usize;
    let mut share = vec![0f32; side * side];
    let steps = (moved * 3.0) as i32;
    let fine = 5;
    for step in -steps..=steps {
        let along = if steps == 0 { 0.0 } else { step as f32 / steps as f32 * moved / 2.0 };
        for i in 0..side * side * (fine * fine) as usize {
            let (x, y) = (i as i32 % (side as i32 * fine), i as i32 / (side as i32 * fine));
            let at = |v: i32| (v as f32 + 0.5) / fine as f32 - reach as f32 - 0.5;
            let far = (at(x) - along * direction.cos()).hypot(at(y) - along * direction.sin());
            let light = 1.0 / (1.0 + ((far - defocus / 2.0 - 0.45) * 6.0).exp());
            share[(y / fine) as usize * side + (x / fine) as usize] += light;
        }
    }
    let all: f32 = share.iter().sum();
    let place = |i: usize| ((i % side) as i32 - reach, (i / side) as i32 - reach);
    share.iter().enumerate().filter(|(_, share)| **share > all * 1e-5).map(|(i, share)| (place(i).0, place(i).1, share / all)).collect()
}

fn spread_out(light: &[Light], width: usize, height: usize, spread: &[(i32, i32, f32)]) -> Vec<Light> {
    let mut result = vec![[0.0; 5]; light.len()];
    for (y, row) in result.chunks_mut(width).enumerate() {
        for &(dx, dy, share) in spread {
            let from = (y as i32 + dy).clamp(0, height as i32 - 1) as usize * width;
            for (x, sum) in row.iter_mut().enumerate() {
                let light = &light[from + (x as i32 + dx).clamp(0, width as i32 - 1) as usize];
                for (sum, light) in sum.iter_mut().zip(light) {
                    *sum += light * share;
                }
            }
        }
    }
    result
}

/// Phones sharpen every photo, which leaves light and dark rims at edges.
fn sharpen(levels: &[[f32; 3]], width: usize, height: usize, amount: f32) -> Vec<[f32; 3]> {
    let at = |x: i32, y: i32| levels[y.clamp(0, height as i32 - 1) as usize * width + x.clamp(0, width as i32 - 1) as usize];
    (0..levels.len())
        .map(|i| {
            let (x, y) = ((i % width) as i32, (i / width) as i32);
            let around = [(-1, 0), (1, 0), (0, -1), (0, 1), (-2, 0), (2, 0), (0, -2), (0, 2)].map(|(dx, dy)| at(x + dx, y + dy));
            std::array::from_fn(|c| levels[i][c] + amount * (levels[i][c] - around.iter().map(|v| v[c]).sum::<f32>() / 8.0))
        })
        .collect()
}
