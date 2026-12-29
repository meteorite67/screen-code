//! In a file of its own so that no other test runs, and slows it, meanwhile.

use std::time::Instant;

use image::{Rgba, RgbaImage};
use screen_code::scan::{prepare, read_at};

/// The slowest case: a full Retina screen with nothing under the click.
#[test]
fn a_miss_on_a_large_screen_is_quick() {
    let screen = RgbaImage::from_fn(3024, 1986, |x, y| {
        // Something busy, like a page of text, rather than plain white.
        let v = if (x / 3 * 7 + y / 9 * 13) % 11 < 4 && y % 24 < 14 { 40 } else { 250 };
        Rgba([v, v, v, 255])
    });
    // As the app does when it starts.
    prepare();
    let start = Instant::now();
    assert_eq!(read_at(&screen, 2000, 1500), None);
    let took = start.elapsed();
    println!("miss took {took:?}");
    // The time limit, plus finishing what was started, on a slow machine.
    assert!(took.as_secs() < 7, "took {took:?}");
}
