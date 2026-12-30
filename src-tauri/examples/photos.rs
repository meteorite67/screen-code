//! Measures how well real photos of codes are read.
//!
//!     cargo run --release --example photos -- <list.tsv> [--missed] [--zoom=2] [--at-once=4]
//!
//! Each line of the list is: group, picture, x, y, expected text. The click
//! position is a fraction of the picture; the text may be empty if unknown, or
//! "-" if there is no code, so that anything read is wrong.
//! Groups ending in "-hopeless" are photos that lost the information. They and
//! the photos without a code count for the wrong answers, not for the share read.
//! Pictures are shown at the size a photo viewer would use, then "clicked".
//! With --zoom, the user has first zoomed in that many times on the code.
//! With --outlines, nothing is clicked. It then counts how many of the codes are
//! pointed out, and how many outlines are not around any code in the list. The
//! position may be left out for a picture without codes.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use image::{imageops, Rgba, RgbaImage};
use screen_code::scan::{point_out, read_at, Outline, Source};

const SCREEN: (u32, u32) = (3024, 1964);
const VIEWER: (f64, f64) = (2000.0, 1500.0);
const NO_CODE: &str = "-";

#[derive(Default)]
struct Score {
    /// Nothing to read in this group, so only wrong answers count.
    only_wrong: bool,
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
    if args.iter().any(|a| a == "--outlines") {
        return count_outlines(&rows, at_once);
    }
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
                    score.only_wrong = expected == NO_CODE || group.ends_with("-hopeless");
                    score.times.push(took);
                    if let (true, Some(code)) = (show_read, &found) {
                        println!("read\t{path}\t{}\t{}\t{}\t{}", row[2], row[3], code.format, code.text.split_whitespace().collect::<Vec<_>>().join(" "));
                    }
                    match found {
                        Some(code) if expected != NO_CODE && (expected.is_empty() || same(&code.text, expected)) => {
                            score.right += 1;
                            score.unchecked += expected.is_empty() as usize;
                            score.printed += (code.source != Source::Code) as usize;
                        }
                        Some(code) => {
                            score.wrong += 1;
                            println!("WRONG {path}: {} {:?}, expected {expected:?}", code.format, code.text);
                        }
                        None if show_missed && expected != NO_CODE => println!("missed {path} at {x:.3},{y:.3}"),
                        None => {}
                    }
                }
            });
        }
    });

    println!("{:<28}{:>7}{:>7}{:>9}{:>11}{:>7}{:>8}{:>9}{:>9}", "group", "photos", "read", "by text", "unchecked", "wrong", "read %", "typical", "slowest");
    let mut all = Score::default();
    for (group, mut score) in scores.into_inner().unwrap() {
        line(&group, &mut score);
        if !score.only_wrong {
            all.total += score.total;
            all.right += score.right;
            all.printed += score.printed;
            all.unchecked += score.unchecked;
        }
        all.wrong += score.wrong;
        all.times.append(&mut score.times);
    }
    line("ALL", &mut all);
}

fn count_outlines(rows: &[Vec<&str>], at_once: usize) {
    let mut photos = BTreeMap::<(&str, &str), Vec<(f64, f64)>>::new();
    for row in rows {
        let codes = photos.entry((row[0], row[1])).or_default();
        if let ([x, y, ..], true) = (&row[2..], row.get(4) != Some(&NO_CODE)) {
            codes.push((x.parse().unwrap(), y.parse().unwrap()));
        }
    }
    let photos: Vec<_> = photos.into_iter().collect();
    // Of each group: codes, those outlined as read, those as unread, other outlines, photos.
    let (next, counts) = (AtomicUsize::new(0), Mutex::new(BTreeMap::<&str, [usize; 5]>::new()));
    std::thread::scope(|threads| {
        for _ in 0..at_once {
            threads.spawn(|| {
                while let Some(((group, path), codes)) = photos.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let Ok(photo) = image::open(path) else {
                        eprintln!("cannot open {path}");
                        continue;
                    };
                    let photo = photo.to_rgba8();
                    let clicks: Vec<_> = codes.iter().map(|(x, y)| show(&photo, *x, *y, 1.0).1).collect();
                    let last = Mutex::new(Vec::new());
                    point_out(&show(&photo, 0.5, 0.5, 1.0).0, || true, |found| *last.lock().unwrap() = found.to_vec());
                    let outlines = last.into_inner().unwrap();
                    let at = |read| clicks.iter().filter(|c| outlines.iter().any(|o| o.read == read && is_around(o, **c))).count();
                    let (read, either) = (at(true), clicks.iter().filter(|c| outlines.iter().any(|o| is_around(o, **c))).count());
                    let others = outlines.iter().filter(|o| !clicks.iter().any(|c| is_around(o, *c))).count();
                    let mut counts = counts.lock().unwrap();
                    let count = counts.entry(group).or_default();
                    for (sum, n) in count.iter_mut().zip([clicks.len(), read, either - read, others, 1]) {
                        *sum += n;
                    }
                }
            });
        }
    });
    println!("{:<18}{:>7}{:>7}{:>8}{:>12}{:>8}", "group", "codes", "read", "unread", "not listed", "photos");
    let mut all = [0; 5];
    let print = |name: &str, [codes, read, unread, others, photos]: [usize; 5]| {
        println!("{name:<18}{codes:>7}{read:>7}{unread:>8}{others:>12}{photos:>8}");
    };
    for (group, count) in counts.into_inner().unwrap() {
        print(group, count);
        all.iter_mut().zip(count).for_each(|(sum, n)| *sum += n);
    }
    print("ALL", all);
}

/// Whether a click is on the outline or a little beside it, as a barcode may be
/// outlined as a strip thinner than it looks.
fn is_around(outline: &Outline, (x, y): (u32, u32)) -> bool {
    let corners = outline.corners;
    let middle = (corners.iter().map(|p| p.x).sum::<f32>() / 4.0, corners.iter().map(|p| p.y).sum::<f32>() / 4.0);
    let along = |a: usize, b: usize| {
        let (dx, dy) = (corners[b].x - corners[a].x, corners[b].y - corners[a].y);
        let length = dx.hypot(dy).max(1.0);
        (((x as f32 - middle.0) * dx + (y as f32 - middle.1) * dy) / length).abs() <= length / 2.0 + 24.0
    };
    along(0, 1) && along(1, 2)
}

fn line(name: &str, s: &mut Score) {
    s.times.sort();
    println!(
        "{name:<28}{:>7}{:>7}{:>9}{:>11}{:>7}{:>7.1}%{:>6} ms{:>6} ms",
        s.total,
        s.right,
        s.printed,
        s.unchecked,
        s.wrong,
        100.0 * s.right as f64 / s.total.max(1) as f64,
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
