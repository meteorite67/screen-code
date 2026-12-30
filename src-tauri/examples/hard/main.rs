//! Makes up hard photos of codes, with their answers.
//!
//!     cargo run --release --example hard -- <folder> --seed=1 [--each=7] [--skip=0] [--half=0] [--only=glare] [--at-once=4]
//!
//! Labels with a code are bent, lit, mirrored in and photographed the way a
//! phone would do it. Real photos show problems all at once; here each group
//! has one main problem, so that it is clear what a change helps against.
//!
//! Prints a list for examples/photos.rs: group, picture, x, y, expected text.
//! Photos that do not hold the information any more get a group ending in
//! "-hopeless": not reading those is right, reading them wrong is not.
//!
//! --half: 0 or 1. Photos of the two halves never have a text in common.
//! --skip: leaves out the first photos of each group, to add more later.

mod chance;
mod judge;
mod label;
mod photo;
mod scene;

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use image::Rgb;

use chance::{hash, Chance};
use label::{is_barcode, print, Print, BARCODES, SQUARE_CODES};
use photo::{take, Scene};
use scene::{mirror_slopes, Camera, Fold, Lamp, Outline, Scratch, Shape};

/// What makes a photo hard.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Problem {
    /// A thin line of glare, along the bars, across them, or at an angle.
    Along,
    Across,
    Diagonal,
    /// A wide soft band.
    Band,
    /// The panes of a window, or several lamp tubes.
    Windows,
    /// A lamp or a flash.
    Spot,
    /// What a lamp looks like in a bottle, or in crumpled wrap.
    Wrap,
    Scratch,
    Fold,
    /// These have a glare line, with something else.
    BlurLine,
    BendLine,
    SmallLine,
    DarkLine,
    /// And these have no glare at all.
    Blur,
    Bend,
    Small,
    Dark,
}
use Problem::*;

const STRENGTHS: [&str; 3] = ["light", "medium", "heavy"];

/// Every group: its name, its problem, and how strong it is if that is fixed.
fn groups() -> Vec<(String, Problem, Option<usize>, bool)> {
    let mut groups = Vec::new();
    for (kind, square) in [("1d", false), ("2d", true)] {
        for (name, problem) in [
            ("along", Along),
            ("across", Across),
            ("diagonal", Diagonal),
            ("band", Band),
            ("windows", Windows),
            ("spot", Spot),
            ("wrap", Wrap),
            ("scratch", Problem::Scratch),
            ("fold", Problem::Fold),
        ] {
            for (strength, word) in STRENGTHS.iter().enumerate() {
                groups.push((format!("{kind} {name} {word}"), problem, Some(strength), square));
            }
        }
        for (name, problem) in [
            ("blur+line", BlurLine),
            ("bend+line", BendLine),
            ("small+line", SmallLine),
            ("dark+line", DarkLine),
            ("blur", Blur),
            ("bend", Bend),
            ("small", Small),
            ("dark", Dark),
        ] {
            groups.push((format!("{kind} {name}"), problem, None, square));
        }
    }
    groups
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| args.iter().find_map(|arg| arg.strip_prefix(&format!("--{name}=")));
    let number = |name: &str, usual: usize| value(name).map_or(usual, |v| v.parse().expect("a number"));
    let folder = Path::new(args.first().expect("a folder"));
    let (seed, half) = (number("seed", 1) as u64, number("half", 0) as u64);
    let (each, skip) = (number("each", 7), number("skip", 0));
    std::fs::create_dir_all(folder).expect("the folder");

    let mut jobs = Vec::new();
    for (place, group) in groups().into_iter().enumerate() {
        if value("only").is_none_or(|only| group.0.contains(only)) {
            // Groups with a fixed strength are many, the others get twice as many photos.
            let times = if group.2.is_some() { 1 } else { 2 };
            jobs.extend((skip * times..(skip + each) * times).map(|i| (group.clone(), place, i)));
        }
    }
    let (next, lines) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|threads| {
        for _ in 0..number("at-once", 4) {
            threads.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(((name, problem, strength, square), place, i)) = jobs.get(at) else { break };
                let own = hash(&format!("{seed} {name} {i}"));
                let formats = if *square { SQUARE_CODES } else { BARCODES };
                let format = formats[(i + place * 3) % formats.len()];
                let scene = scene(format, *problem, *strength, half, own);
                let photo = take(&scene);
                let verdict = judge::judge(&scene, &photo);
                let file = folder.join(format!("{}-{}-{i:03}.jpg", name.replace([' ', '+'], "-"), short(&scene.print)));
                std::fs::write(&file, &photo.jpeg).expect("write");
                let click = click(&scene, own);
                let group = if verdict.possible { name.clone() } else { format!("{name}-hopeless") };
                eprintln!("{group}\t{}\tlost {:.0}%\tsquare {:.1} px\tblur {:.1}", file.display(), verdict.lost * 100.0, verdict.square, scene.defocus.max(scene.motion.0) / verdict.square);
                lines.lock().unwrap().push((at, format!("{group}\t{}\t{:.4}\t{:.4}\t{}", file.display(), click.0, click.1, scene.print.text)));
            });
        }
    });
    let mut lines = lines.into_inner().unwrap();
    lines.sort();
    for (_, line) in lines {
        println!("{line}");
    }
}

fn short(print: &Print) -> String {
    print.format.to_string().to_lowercase().replace(['-', ' '], "")
}

/// People click near the middle, not in it.
fn click(scene: &Scene, seed: u64) -> (f32, f32) {
    let mut chance = Chance::new(seed ^ 0xC11C);
    let (width, height) = scene.print.size;
    let (x, y) = scene.camera.seen_at(&scene.shape, width * chance.between(-0.15, 0.15), height * chance.between(-0.15, 0.15));
    (x / scene.camera.width as f32, y / scene.camera.height as f32)
}

fn scene(format: zxingcpp::BarcodeFormat, problem: Problem, strength: Option<usize>, half: u64, seed: u64) -> Scene {
    let mut chance = Chance::new(seed);
    let print = print(format, half, &mut chance);
    let barcode = is_barcode(format);
    let strength = strength.unwrap_or_else(|| chance.below(3));
    let (width, height) = print.size;
    let longest = width.max(height);

    // The photo, and how large the code is in it.
    let frame = chance.pick(&[(1600, 1200), (1440, 1080), (1200, 1600), (1500, 1125), (1280, 960)]);
    let small = matches!(problem, Small | SmallLine);
    let square = if small {
        if barcode { chance.between(1.15, 1.75) } else { chance.between(1.9, 2.7) }
    } else {
        let share = if barcode { chance.between(0.3, 0.62) } else { chance.between(0.2, 0.42) };
        (frame.0 as f32 * share / longest).clamp(if barcode { 2.2 } else { 3.2 }, 16.0)
    };

    let shape = shape_for(problem, (width, height), &mut chance);
    let zoom = frame.0 as f32 * chance.between(1.0, 1.5);
    let tilt = if chance.happens(0.4) { chance.between(0.25, 0.7) } else { chance.between(0.0, 0.25) };
    let roll = if chance.happens(0.2) { chance.between(-PI, PI) } else { chance.between(-0.25, 0.25) };
    let aim = (width * chance.between(-0.25, 0.25), height * chance.between(-0.25, 0.25));
    let camera = Camera::new(frame, zoom, zoom / square, aim, tilt, chance.between(0.0, TAU), roll);

    let blurred = matches!(problem, Blur | BlurLine);
    let mut defocus = square * chance.between(0.0, if small { 0.5 } else { 0.8 });
    let mut motion = (0.0, chance.between(0.0, PI));
    if blurred {
        let most = if barcode { 2.4 } else { 1.7 };
        if chance.happens(0.6) {
            defocus = square * chance.between(most * 0.55, most);
        } else {
            (defocus, motion.0) = (square * chance.between(0.0, 0.5), square * chance.between(most * 0.6, most * 1.1));
        }
    }
    let dark = matches!(problem, Dark | DarkLine);
    let mut scene = Scene {
        shape,
        camera,
        lamps: Vec::new(),
        ripples: Vec::new(),
        scratches: Vec::new(),
        cracks: Vec::new(),
        paper_shine: if chance.happens(0.6) { 1.0 } else { chance.between(0.6, 1.0) },
        uneven: (chance.between(0.05, 0.4), chance.between(0.0, TAU)),
        shadow: chance.happens(0.25).then(|| {
            let at = (width * chance.between(-0.5, 0.5), height * chance.between(-0.5, 0.5));
            let edge = Fold { at, angle: chance.between(0.0, TAU), slope: 0.0, round: longest * chance.between(0.02, 0.12), reach: 1.0 };
            (edge, chance.between(0.3, 0.6))
        }),
        room: Rgb(chance.pick(&[[90, 80, 70], [150, 145, 140], [50, 55, 60], [110, 85, 60], [180, 185, 190]])),
        defocus,
        motion,
        exposure: if dark { chance.between(0.08, 0.25) } else { chance.between(0.45, 0.85) },
        electrons: if dark { chance.between(50.0, 220.0) } else { chance.between(500.0, 5000.0) },
        contrast: chance.between(0.0, 0.5),
        sharpening: chance.between(0.0, 0.9),
        tint: [chance.between(0.94, 1.06), 1.0, chance.between(0.88, 1.06)],
        quality: 55 + chance.below(38) as u8,
        seed: chance.next(),
        print,
    };
    match problem {
        Problem::Scratch => scratch(&mut scene, strength, &mut chance),
        Problem::Fold => fold(&mut scene, strength, &mut chance),
        Blur | Bend | Small | Dark => {}
        _ => shine(&mut scene, problem, strength, &mut chance),
    }
    scene
}

fn shape_for(problem: Problem, (width, height): (f32, f32), chance: &mut Chance) -> Shape {
    let longest = width.max(height);
    let bottle = |upright: bool, chance: &mut Chance| {
        // How far around the bottle the code reaches, from its middle.
        let around = if matches!(problem, Bend | BendLine) { chance.between(0.5, 1.0) } else { chance.between(0.25, 0.75) };
        let half = if upright { width } else { height } / 2.0;
        Shape::Bottle { radius: (half / around).max(longest * 0.45), upright }
    };
    let bag = |rough: f32, chance: &mut Chance| {
        let waves = (0..4).map(|_| {
            let (step, angle) = (TAU / (longest * chance.between(0.5, 1.6)), chance.between(0.0, TAU));
            [step * angle.cos(), step * angle.sin(), chance.between(0.0, TAU), rough * chance.between(0.4, 1.0) / step]
        });
        Shape::Sheet { waves: waves.collect(), folds: Vec::new() }
    };
    let flat = Shape::Sheet { waves: Vec::new(), folds: Vec::new() };
    match problem {
        Wrap => if chance.happens(0.65) { bottle(chance.happens(0.5), chance) } else { bag(0.05, chance) },
        // On a bottle, a lamp is always drawn out along the bottle.
        Along if chance.happens(0.4) => bottle(true, chance),
        Across if chance.happens(0.4) => bottle(false, chance),
        Bend | BendLine => if chance.happens(0.6) { bottle(chance.happens(0.5), chance) } else { bag(0.13, chance) },
        Along | Across | Diagonal if chance.happens(0.4) => bag(0.002, chance),
        _ if chance.happens(0.3) => bag(0.01, chance),
        _ => flat,
    }
}

/// Lamps, windows and flashes that are mirrored in the label.
fn shine(scene: &mut Scene, problem: Problem, strength: usize, chance: &mut Chance) {
    let (width, height) = scene.print.size;
    let (longest, shortest) = (width.max(height), width.min(height));
    let pick = |ranges: [(f32, f32); 3], chance: &mut Chance| chance.between(ranges[strength].0, ranges[strength].1);
    // Where on the code the middle of the glare is.
    let at = (width * chance.between(-0.3, 0.3), height * chance.between(-0.25, 0.25));
    // White paper is 1; from about 1.5 on, black and white both come out white.
    let bright = pick([(0.35, 0.8), (0.9, 2.0), (2.5, 8.0)], chance);
    let in_dark = if matches!(problem, DarkLine) { 2.5 } else { 1.0 };
    let add = |scene: &mut Scene, outline, angle, soft, strength: f32, at| {
        let lamp = Lamp::new(outline, angle, soft, strength * in_dark, at, &scene.camera, &scene.shape);
        scene.lamps.push(lamp);
    };
    let tilted = chance.sign() * chance.between(0.4, 1.17);
    let upright = match scene.shape {
        Shape::Bottle { upright, .. } => Some(upright),
        Shape::Sheet { .. } => None,
    };
    match problem {
        Band => {
            let half_width = longest * pick([(0.08, 0.16), (0.12, 0.22), (0.18, 0.3)], chance);
            let bright = pick([(0.3, 0.7), (0.7, 1.4), (1.3, 3.0)], chance);
            let soft = half_width * chance.between(0.5, 1.0);
            add(scene, Outline::Line { half_width, half_length: longest * 3.0 }, chance.between(0.0, PI), soft, bright, at);
        }
        Windows if chance.happens(0.5) => {
            let half_width = longest * pick([(0.12, 0.2), (0.16, 0.28), (0.22, 0.36)], chance);
            let half_height = half_width * chance.between(0.8, 1.6);
            let panes = (1.0 + chance.below(3) as f32, 1.0 + chance.below(3) as f32);
            let outline = Outline::Window { half_width, half_height, panes, bar: half_width * chance.between(0.08, 0.2) };
            add(scene, outline, chance.between(-0.4, 0.4), longest * chance.between(0.004, 0.02), bright * 0.7, at);
        }
        Windows => {
            let angle = chance.between(0.0, PI);
            let gap = longest * chance.between(0.14, 0.3);
            let half_width = longest * pick([(0.006, 0.015), (0.012, 0.028), (0.02, 0.04)], chance);
            for i in 0..2 + chance.below(3) {
                let off = (i as f32 - 1.0) * gap;
                let at = (at.0 - angle.sin() * off, at.1 + angle.cos() * off);
                let half_length = longest * chance.between(0.3, 0.9);
                add(scene, Outline::Line { half_width, half_length }, angle, half_width * chance.between(0.2, 0.7), bright, at);
            }
        }
        Spot => {
            let radius = shortest * pick([(0.08, 0.14), (0.13, 0.22), (0.2, 0.34)], chance);
            let bright = pick([(0.9, 2.0), (2.0, 5.0), (4.0, 15.0)], chance);
            add(scene, Outline::Round { radius }, 0.0, radius * chance.between(0.12, 0.6), bright, at);
        }
        Wrap => {
            // A film over the label has small dents that tear the glare apart. The
            // flatter the label, the smaller the dents that are enough for that.
            let slopes = mirror_slopes(&scene.camera, &scene.shape, at);
            let steepest = slopes.iter().map(|slope| slope.0.hypot(slope.1)).fold(0.0, f32::max);
            let main = chance.between(0.0, TAU);
            for _ in 0..5 {
                let (step, angle) = (TAU / (longest * chance.between(0.08, 0.5)), main + chance.between(-0.6, 0.6));
                let tear = pick([(0.05, 0.25), (0.15, 0.45), (0.25, 0.75)], chance);
                scene.ripples.push([step * angle.cos(), step * angle.sin(), chance.between(0.0, TAU), tear * steepest / (2.0 * step)]);
            }
            let half_width = longest * pick([(0.01, 0.03), (0.02, 0.05), (0.04, 0.09)], chance);
            let angle = if upright.unwrap_or(chance.happens(0.5)) { FRAC_PI_2 } else { 0.0 };
            add(scene, Outline::Line { half_width, half_length: longest * chance.between(0.5, 2.0) }, angle, half_width * chance.between(0.3, 0.8), bright, at);
        }
        _ => {
            let angle = match (problem, upright) {
                (Along, _) | (_, Some(true)) => FRAC_PI_2 + chance.between(-0.06, 0.06),
                (Across, _) | (_, Some(false)) => chance.between(-0.06, 0.06),
                (Diagonal, _) => tilted,
                _ => chance.between(0.0, PI),
            };
            let half_width = longest * pick([(0.007, 0.016), (0.014, 0.034), (0.028, 0.06)], chance);
            let half_length = longest * chance.between(0.7, 3.0);
            add(scene, Outline::Line { half_width, half_length }, angle, half_width * chance.between(0.2, 0.9), bright, at);
        }
    }
}

fn scratch(scene: &mut Scene, strength: usize, chance: &mut Chance) {
    let size = scene.print.size;
    let main = chance.between(0.0, PI);
    let (count, width) = [(1 + chance.below(3), (0.3, 0.7)), (2 + chance.below(3), (0.6, 1.4)), (3 + chance.below(5), (1.0, 2.6))][strength];
    for _ in 0..count {
        let angle = if chance.happens(0.7) { main + chance.between(-0.2, 0.2) } else { chance.between(0.0, PI) };
        let width = chance.between(width.0, width.1) * (size.0.max(size.1) / 60.0).max(1.0);
        scene.scratches.push(Scratch::random(size, width, angle, chance));
    }
}

/// A sharp fold through the code. It bends the code, cracks the ink, and its
/// two sides catch the light differently.
fn fold(scene: &mut Scene, strength: usize, chance: &mut Chance) {
    let (width, height) = scene.print.size;
    let longest = width.max(height);
    let slope = [(0.08, 0.2), (0.18, 0.35), (0.3, 0.55)][strength];
    let crack = [(0.0, 0.25), (0.2, 0.6), (0.5, 1.3)][strength];
    let Shape::Sheet { folds, .. } = &mut scene.shape else { return };
    for _ in 0..1 + chance.below(strength + 1) {
        let fold = Fold {
            at: (width * chance.between(-0.35, 0.35), height * chance.between(-0.35, 0.35)),
            angle: chance.between(0.0, PI),
            slope: chance.sign() * chance.between(slope.0, slope.1),
            round: chance.between(0.4, 1.5),
            reach: longest * chance.between(0.08, 0.3),
        };
        folds.push(fold);
        scene.cracks.push((fold, chance.between(crack.0, crack.1)));
    }
    // A window somewhere, so that the slopes shine.
    let at = (width * chance.between(-0.3, 0.3), height * chance.between(-0.3, 0.3));
    let outline = Outline::Round { radius: longest * chance.between(0.1, 0.4) };
    let bright = [0.4, 0.8, 1.6][strength] * chance.between(0.4, 1.2);
    let lamp = Lamp::new(outline, 0.0, longest * chance.between(0.05, 0.15), bright, at, &scene.camera, &scene.shape);
    scene.lamps.push(lamp);
}
