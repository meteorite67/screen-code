//! Pointing out the codes on a screen before anything is clicked.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use image::RgbaImage;
use zxingcpp::Binarizer;

use super::locate::{self, Place};
use super::sheet::Sheet;
use super::tally::Tally;
use super::{closer, read, Code, Corners};

/// Something to point out to the user.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outline {
    /// In image pixels.
    pub corners: Corners,
    /// Whether it was read. If not, it only looks like a code.
    pub read: bool,
}

/// How many places that look like a code are pointed out at most.
const MOST_PLACES: usize = 40;

/// The largest of them, compared with the longer side of the screen. Nobody
/// needs to be told about something larger, and most of it is no code: blinds,
/// shelves, whole tables.
const LARGEST_PLACE: f32 = 0.3;

/// Few, so that the computer stays quick and a click is not held up.
const WORKERS: usize = 3;

/// The codes that are easy to find. Used to outline codes for the user; a code
/// that is not outlined may still be readable once it is clicked.
pub fn find_all(image: &RgbaImage) -> Vec<Code> {
    easy(&Sheet::whole(image))
}

/// Points out all codes, for as long as `go_on` says so. Each time there is
/// something new, `tell` is given all outlines so far: first the codes that are
/// easy to read, then what looks like one, then those read after a closer look.
pub fn point_out(image: &RgbaImage, go_on: impl Fn() -> bool + Sync, tell: impl Fn(&[Outline]) + Sync) {
    let sheet = Sheet::whole(image);
    let codes = easy(&sheet);
    let mut outlines: Vec<Outline> = codes.iter().map(|code| Outline { corners: code.corners, read: true }).collect();
    tell(&outlines);

    let mut places = locate::everywhere(&sheet.gray, &go_on);
    let largest = image.width().max(image.height()) as f32 * LARGEST_PLACE;
    places.retain(|place| {
        let (middle, half) = (place.frame.middle, place.frame.half);
        half.0.max(half.1) * 2.0 <= largest && !codes.iter().any(|code| code.distance(middle) == 0.0 || place.frame.holds(code.middle()))
    });
    places.truncate(MOST_PLACES);
    if places.is_empty() || !go_on() {
        return;
    }
    let first = outlines.len();
    outlines.extend(places.iter().map(|place| Outline { corners: place.frame.corners(), read: false }));
    tell(&outlines);
    look_closer(&sheet, &places, go_on, |i, code| {
        outlines[first + i] = Outline { corners: code.corners, read: true };
        tell(&outlines);
    });
}

/// Tries to read each place: first all of them in the likeliest way, then all in
/// the next. Says which one was read.
fn look_closer(
    sheet: &Sheet,
    places: &[Place],
    go_on: impl Fn() -> bool + Sync,
    was_read: impl FnMut(usize, Code) + Send,
) {
    let tallies: Vec<_> = places.iter().map(|place| Mutex::new(Tally::new(place.frame.middle))).collect();
    let next = AtomicUsize::new(0);
    let was_read = Mutex::new(was_read);
    std::thread::scope(|threads| {
        for _ in 0..WORKERS {
            threads.spawn(|| {
                while go_on() {
                    let look = next.fetch_add(1, Ordering::Relaxed);
                    let (way, i) = (look / places.len(), look % places.len());
                    if way >= closer::WAYS {
                        break;
                    }
                    if tallies[i].lock().unwrap().has_code() {
                        continue;
                    }
                    let (part, limit) = closer::look(sheet, &places[i], way);
                    let codes = read(&part, limit);
                    let mut tally = tallies[i].lock().unwrap();
                    let known = tally.has_code();
                    tally.add(codes);
                    if let (false, Some(code)) = (known, tally.answer()) {
                        was_read.lock().unwrap()(i, code);
                    }
                }
            });
        }
    });
}

fn easy(sheet: &Sheet) -> Vec<Code> {
    let half = sheet.resized(0.5, 0.5);
    let mut found: Vec<Code> = Vec::new();
    let mut add = |codes: Vec<Code>| {
        for code in codes {
            if found.iter().all(|other| other.distance(code.middle()) > 0.0) {
                found.push(code);
            }
        }
    };
    std::thread::scope(|threads| {
        let whole = threads.spawn(|| read(sheet, Binarizer::LocalAverage));
        let smaller = threads.spawn(|| read(&half, Binarizer::LocalAverage));
        #[cfg(target_os = "macos")]
        let apple = threads.spawn(|| super::read_with_apple(sheet));
        add(whole.join().unwrap_or_default());
        add(smaller.join().unwrap_or_default());
        #[cfg(target_os = "macos")]
        add(apple.join().unwrap_or_default());
    });
    found
}
