//! Pointing out codes that cannot be read at once, and searching where the user
//! clicks or draws a box.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use image::{imageops, GrayImage, Luma, Rgba, RgbaImage};
use screen_code::scan::{find_all, point_out, prepare, read_at, read_at_until, read_in, Outline, Point, Rectangle, Stop};
use zxingcpp::BarcodeFormat as F;

fn draw(format: F, text: &str, scale: i32) -> GrayImage {
    let options = zxingcpp::write().scale(scale).add_quiet_zones(true);
    let picture = zxingcpp::create(format).from_str(text).and_then(|code| code.to_image_with(&options)).expect("draw");
    GrayImage::from_raw(picture.width() as u32, picture.height() as u32, picture.data()).expect("size")
}

fn screen() -> RgbaImage {
    RgbaImage::from_pixel(1600, 1000, Rgba([255, 255, 255, 255]))
}

/// Returns the middle.
fn paste(screen: &mut RgbaImage, code: &GrayImage, left: u32, top: u32) -> (u32, u32) {
    for (x, y, Luma([v])) in code.enumerate_pixels() {
        screen.put_pixel(left + x, top + y, Rgba([*v, *v, *v, 255]));
    }
    (left + code.width() / 2, top + code.height() / 2)
}

/// The picture that is also used to test the whole app, tests/e2e. If this test
/// fails, those will as well.
#[test]
fn a_click_reads_a_blurry_code_that_is_not_seen_at_first() {
    let photo = image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/e2e/blurry.png")).unwrap().to_rgba8();
    let mut s = screen();
    imageops::replace(&mut s, &photo, 200, 300);
    assert_eq!(find_all(&s), []);
    assert_eq!(read_at(&s, 550, 510).unwrap().text, "LOOK-CLOSER-1");
    assert_eq!(boxed(&s, 210, 310, 890, 710).as_deref(), Some("LOOK-CLOSER-1"));
}

/// The first use of the system's readers can take very long, and cannot be
/// stopped. The app gets them going when it starts.
fn warm_up() {
    prepare();
    let mut s = screen();
    let (x, y) = paste(&mut s, &draw(F::QRCode, "warm", 4), 300, 300);
    assert!(read_at(&s, x, y).is_some());
}

/// All outlines at the end, and how many there were each time.
fn outlines(screen: &RgbaImage) -> (Vec<Outline>, Vec<usize>) {
    let last = Mutex::new((Vec::new(), Vec::new()));
    point_out(screen, || true, |found| {
        let mut last = last.lock().unwrap();
        last.0 = found.to_vec();
        last.1.push(found.len());
    });
    last.into_inner().unwrap()
}

fn is_around(outline: &Outline, (x, y): (u32, u32)) -> bool {
    let ends = |pick: fn(&Point) -> f32| {
        outline.corners.iter().map(pick).fold((f32::MAX, f32::MIN), |(low, high), v| (low.min(v), high.max(v)))
    };
    let (across, down) = (ends(|p| p.x), ends(|p| p.y));
    (across.0..across.1).contains(&(x as f32)) && (down.0..down.1).contains(&(y as f32))
}

/// A QR code of which two corners are gone, so that no reader can use it.
fn hopeless(scale: i32) -> GrayImage {
    let mut code = draw(F::QRCode, "https://example.com/two-corners-are-missing", scale);
    let part = code.width() / 3;
    for (x, y, pixel) in code.enumerate_pixels_mut() {
        if y < part && (x / 7 + y / 5) % 2 == 0 {
            *pixel = Luma([255]);
        }
    }
    code
}

/// Lines of ordinary text, made of the letters printed below barcodes.
fn page_of_text() -> RgbaImage {
    let words = ["Ordinary text about", "nothing much, with", "Numbers 12 and 1987", "in it; no codes here"];
    let lines: Vec<GrayImage> = words
        .iter()
        .map(|words| {
            let options = zxingcpp::write().scale(2).add_hrt(true);
            let picture = zxingcpp::create(F::Code128).from_str(words).and_then(|code| code.to_image_with(&options)).unwrap();
            let (width, height) = (picture.width() as u32, picture.height() as u32);
            let label = GrayImage::from_raw(width, height, picture.data()).unwrap();
            // The bars end at about 88% of the height.
            imageops::crop_imm(&label, 0, height * 22 / 25, width, height - height * 22 / 25).to_image()
        })
        .collect();
    let mut page = screen();
    let (width, height) = (lines[0].width(), lines[0].height());
    for row in 0..960 / height {
        for column in 0..1600 / (width + 40) {
            let line = &lines[((row * 3 + column) % 4) as usize];
            paste(&mut page, line, 20 + column * (width + 40), 10 + row * height);
        }
    }
    page
}

#[test]
fn points_out_what_was_read_and_what_only_looks_like_a_code() {
    let mut s = screen();
    let good = paste(&mut s, &draw(F::QRCode, "easy", 5), 100, 100);
    let bad = paste(&mut s, &hopeless(6), 700, 400);
    let (found, counts) = outlines(&s);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|outline| outline.read && is_around(outline, good)), "{found:?}");
    assert!(found.iter().any(|outline| !outline.read && is_around(outline, bad)), "{found:?}");
    // The one that is easy to read does not wait for the other.
    assert_eq!(counts[0], 1);
}

#[test]
#[ignore = "the two halves do not score well enough yet; clicking still reads it"]
fn points_out_a_barcode_split_by_a_reflection_as_one() {
    let mut code = draw(F::EAN13, "4006381333931", 4);
    code = imageops::resize(&code, code.width(), 220, imageops::FilterType::Triangle);
    // Too blurred to be read, with a white line right through the middle.
    code = imageops::blur(&code, 5.5);
    for y in 100..122 {
        for x in 0..code.width() {
            code.put_pixel(x, y, Luma([255]));
        }
    }
    let mut s = screen();
    let (x, y) = paste(&mut s, &code, 500, 300);
    let (found, _) = outlines(&s);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(is_around(&found[0], (x, y - 80)) && is_around(&found[0], (x, y + 80)), "{found:?}");
}

#[test]
fn points_out_nothing_on_a_page_of_text() {
    let (found, _) = outlines(&page_of_text());
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn stops_pointing_out_at_once_when_told_to() {
    warm_up();
    let mut s = page_of_text();
    paste(&mut s, &hopeless(6), 700, 400);
    let (wanted, told) = (AtomicBool::new(true), Mutex::new(0));
    let start = Mutex::new(Instant::now());
    point_out(&s, || wanted.load(Ordering::Relaxed), |_| {
        *told.lock().unwrap() += 1;
        *start.lock().unwrap() = Instant::now();
        wanted.store(false, Ordering::Relaxed);
    });
    assert_eq!(*told.lock().unwrap(), 1);
    let took = start.lock().unwrap().elapsed();
    assert!(took < Duration::from_millis(1500), "took {took:?}");
}

#[test]
fn reads_a_code_that_was_clicked_off_the_middle() {
    let tilted = |code: &GrayImage, degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        RgbaImage::from_fn(1600, 1000, |x, y| {
            let (x, y) = (x as f32 - 800.0, y as f32 - 500.0);
            let (u, v) = (x * cos + y * sin + code.width() as f32 / 2.0, y * cos - x * sin + code.height() as f32 / 2.0);
            let on_it = u >= 0.0 && v >= 0.0 && u < code.width() as f32 && v < code.height() as f32;
            let v = if on_it { code.get_pixel(u as u32, v as u32).0[0] } else { 220 };
            Rgba([v, v, v, 255])
        })
    };
    for (format, text) in [(F::QRCode, "https://example.com/off"), (F::DataMatrix, "OFF-THE-MIDDLE"), (F::Code128, "OFF-1234")] {
        for scale in [2, 5, 10] {
            let code = draw(format, text, scale);
            let photo = tilted(&code, 20.0);
            // A third of the way out from the middle, in three directions.
            for (across, down) in [(0.33, 0.0), (-0.25, 0.25), (0.0, -0.33)] {
                let click = (800.0 + across * code.width() as f32, 500.0 + down * code.height() as f32);
                let got = read_at(&photo, click.0 as u32, click.1 as u32).map(|code| code.text);
                assert_eq!(got.as_deref(), Some(text), "{format} at {scale} clicked at {across}, {down}");
            }
        }
    }
}

#[test]
fn a_stopped_search_ends_soon() {
    warm_up();
    let s = page_of_text();
    let stop = Stop::default();
    std::thread::scope(|threads| {
        let search = threads.spawn(|| (read_at_until(&s, 800, 500, &stop), Instant::now()));
        std::thread::sleep(Duration::from_millis(100));
        let stopped = Instant::now();
        stop.now();
        let (code, ended) = search.join().unwrap();
        assert_eq!(code, None);
        let took = ended.saturating_duration_since(stopped);
        assert!(took < Duration::from_millis(1500), "took {took:?}");
    });
    // The same for a search that starts too late.
    let start = Instant::now();
    assert_eq!(read_in(&s, Rectangle { left: 100, top: 100, right: 900, bottom: 700 }, &stop), None);
    assert!(start.elapsed() < Duration::from_millis(1500), "took {:?}", start.elapsed());
}

fn boxed(s: &RgbaImage, left: u32, top: u32, right: u32, bottom: u32) -> Option<String> {
    let area = Rectangle { left, top, right, bottom };
    read_in(s, area, &Stop::default()).map(|code| {
        // The corners must be those on the whole screen.
        let middle = code.corners.iter().fold((0.0, 0.0), |sum, p| (sum.0 + p.x / 4.0, sum.1 + p.y / 4.0));
        let near = (left as f32 - 20.0..right as f32 + 20.0).contains(&middle.0) && (top as f32 - 20.0..bottom as f32 + 20.0).contains(&middle.1);
        assert!(near, "{:?} is outside the box", code.corners);
        code.text
    })
}

#[test]
fn reads_the_code_in_a_box() {
    let mut s = screen();
    let code = draw(F::QRCode, "boxed", 5);
    let (width, height) = code.dimensions();
    paste(&mut s, &code, 300, 200);
    // Tight, loose, and drawn right on the outer squares.
    for extra in [0, 60, 190] {
        assert_eq!(boxed(&s, 300 - extra, 200 - extra, 300 + width + extra, 200 + height + extra).as_deref(), Some("boxed"));
    }
    assert_eq!(boxed(&s, 318, 218, 282 + width, 182 + height).as_deref(), Some("boxed"));
    let barcode = draw(F::Code128, "BOX-128", 3);
    paste(&mut s, &barcode, 900, 700);
    assert_eq!(boxed(&s, 890, 690, 910 + barcode.width(), 710 + barcode.height()).as_deref(), Some("BOX-128"));
}

#[test]
fn takes_the_largest_code_in_a_box() {
    let mut s = screen();
    paste(&mut s, &draw(F::QRCode, "small", 2), 200, 200);
    paste(&mut s, &draw(F::QRCode, "large", 8), 400, 200);
    paste(&mut s, &draw(F::QRCode, "outside", 12), 1000, 200);
    assert_eq!(boxed(&s, 180, 180, 700, 500).as_deref(), Some("large"));
}

#[test]
fn takes_the_middle_one_of_equal_codes_in_a_box() {
    let mut s = screen();
    for (i, text) in ["left", "middle", "right"].into_iter().enumerate() {
        paste(&mut s, &draw(F::QRCode, text, 5), 200 + i as u32 * 200, 300);
    }
    assert_eq!(boxed(&s, 180, 250, 780, 500).as_deref(), Some("middle"));
}

#[test]
fn a_box_with_nothing_in_it_or_beyond_the_screen_is_safe() {
    let s = screen();
    assert_eq!(boxed(&s, 100, 100, 500, 400), None);
    assert_eq!(boxed(&s, 100, 100, 100, 400), None);
    assert_eq!(boxed(&s, 5000, 5000, 6000, 6000), None);
    assert_eq!(boxed(&s, 1500, 900, 6000, 6000), None);
}
