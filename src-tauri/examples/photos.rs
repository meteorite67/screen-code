//! Measures how well real photos of codes are read.
//!
//!     cargo run --release --example photos -- <list.tsv> [--missed] [--zoom=2] [--at-once=4]
//!
//! Each line of the list is: group, picture, x, y, expected text. The click
//! position is a fraction of the picture; the text may be empty if unknown.
//! Pictures are shown at the size a photo viewer would use, then "clicked".
//! With --zoom, the user has first zoomed in that many times on the code.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use image::{imageops, Rgba, RgbaImage};
use screen_code::scan::{read_at, Source};

const SCREEN: (u32, u32) = (3024, 1964);
const VIEWER: (f64, f64) = (2000.0, 1500.0);

#[derive(Default)]
struct Score {
    total: usize,
    right: usize,
    /// Of those, read from the printed number.
    printed: usize,
    /// Of those, where the right answer is not known.
    unchecked: usize,
    wrong: usize,
    times: Vec<Duration>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The first use of the system's text reader can take long; not counted.
    screen_code::scan::prepare();
    let list = std::fs::read_to_string(&args[0]).expect("list");
    let zoom: f64 = args.iter().find_map(|a| a.strip_prefix("--zoom=")).map_or(1.0, |z| z.parse().expect("zoom"));
    // One photo at a time gives true timings; more at once is quicker.
    let at_once: usize = args.iter().find_map(|a| a.strip_prefix("--at-once=")).map_or(1, |n| n.parse().expect("at-once"));
    let show_read = args.iter().any(|a| a == "--read");
    let show_missed = args.iter().any(|a| a == "--missed");
    let rows: Vec<Vec<&str>> = list.lines().map(|line| line.split('\t').collect()).collect();
    let (next, scores) = (AtomicUsize::new(0), Mutex::new(BTreeMap::<String, Score>::new()));

    std::thread::scope(|threads| {
        for _ in 0..at_once {
            threads.spawn(|| {
                while let Some(row) = rows.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (group, path) = (row[0], row[1]);
                    let (x, y): (f64, f64) = (row[2].parse().unwrap(), row[3].parse().unwrap());
                    let expected = row.get(4).copied().unwrap_or("");
                    let Ok(photo) = image::open(path) else {
                        eprintln!("cannot open {path}");
                        continue;
                    };
                    let (screen, click) = show(&photo.to_rgba8(), x, y, zoom);
                    let start = Instant::now();
                    let found = read_at(&screen, click.0, click.1);
                    let took = start.elapsed();

                    let mut scores = scores.lock().unwrap();
                    let score = scores.entry(group.into()).or_default();
                    score.total += 1;
                    score.times.push(took);
                    if let (true, Some(code)) = (show_read, &found) {
                        println!("read\t{path}\t{}\t{}\t{}\t{}", row[2], row[3], code.format, code.text.split_whitespace().collect::<Vec<_>>().join(" "));
                    }
                    match found {
                        Some(code) if expected.is_empty() || same(&code.text, expected) => {
                            score.right += 1;
                            score.unchecked += expected.is_empty() as usize;
                            score.printed += (code.source != Source::Code) as usize;
                        }
                        Some(code) => {
                            score.wrong += 1;
                            println!("WRONG {path}: {} {:?}, expected {expected:?}", code.format, code.text);
                        }
                        None if show_missed => println!("missed {path} at {x:.3},{y:.3}"),
                        None => {}
                    }
                }
            });
        }
    });

    println!("{:<18}{:>7}{:>7}{:>9}{:>11}{:>7}{:>8}{:>9}{:>9}", "group", "photos", "read", "by text", "unchecked", "wrong", "read %", "typical", "slowest");
    let mut all = Score::default();
    for (group, mut score) in scores.into_inner().unwrap() {
        line(&group, &mut score);
        all.total += score.total;
        all.right += score.right;
        all.wrong += score.wrong;
        all.printed += score.printed;
        all.unchecked += score.unchecked;
        all.times.append(&mut score.times);
    }
    line("ALL", &mut all);
}

fn line(name: &str, s: &mut Score) {
    s.times.sort();
    println!(
        "{name:<18}{:>7}{:>7}{:>9}{:>11}{:>7}{:>7.1}%{:>6} ms{:>6} ms",
        s.total,
        s.right,
        s.printed,
        s.unchecked,
        s.wrong,
        100.0 * s.right as f64 / s.total as f64,
        s.times[s.times.len() / 2].as_millis(),
        s.times.last().unwrap().as_millis(),
    );
}

/// Unknown digits and spacing differ between answer lists, so compare loosely:
/// an EAN-13 starting with 0 and its UPC-A are the same number.
fn same(a: &str, b: &str) -> bool {
    let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").trim_start_matches('0').to_owned();
    clean(a) == clean(b)
}

fn show(photo: &RgbaImage, x: f64, y: f64, zoom: f64) -> (RgbaImage, (u32, u32)) {
    let (w, h) = (photo.width() as f64, photo.height() as f64);
    let scale = (VIEWER.0 / w).min(VIEWER.1 / h) * zoom;
    // Only the part that fits on the screen, around the code once zoomed in.
    let part = |size: f64, screen: u32, at: f64| {
        let length = size.min(screen as f64 / scale);
        ((at * size - length / 2.0).clamp(0.0, size - length), length)
    };
    let ((left, width), (top, height)) = (part(w, SCREEN.0, x), part(h, SCREEN.1, y));
    let part = imageops::crop_imm(photo, left as u32, top as u32, width as u32, height as u32).to_image();
    let (shown_w, shown_h) = ((width * scale) as u32, (height * scale) as u32);
    let sized = imageops::resize(&part, shown_w, shown_h, imageops::FilterType::Triangle);
    let mut screen = RgbaImage::from_pixel(SCREEN.0, SCREEN.1, Rgba([30, 30, 30, 255]));
    let (dx, dy) = ((SCREEN.0 - shown_w) / 2, (SCREEN.1 - shown_h) / 2);
    imageops::replace(&mut screen, &sized, dx.into(), dy.into());
    (screen, (dx + ((x * w - left) * scale) as u32, dy + ((y * h - top) * scale) as u32))
}
