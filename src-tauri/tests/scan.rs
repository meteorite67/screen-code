//! Draws real codes onto pretend screens and checks that a click reads them.

use image::{imageops, GrayImage, Luma, Rgba, RgbaImage};
use screen_code::scan::{find_all, read_at};
use zxingcpp::BarcodeFormat as F;

const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

fn draw(format: F, text: &str, scale: i32) -> GrayImage {
    let code = zxingcpp::create(format).from_str(text).expect("create");
    let picture = code
        .to_image_with(&zxingcpp::write().scale(scale).add_quiet_zones(true))
        .expect("draw");
    GrayImage::from_raw(picture.width() as u32, picture.height() as u32, picture.data()).expect("size")
}

fn paste(screen: &mut RgbaImage, code: &GrayImage, left: u32, top: u32) -> (u32, u32) {
    for (x, y, Luma([v])) in code.enumerate_pixels() {
        screen.put_pixel(left + x, top + y, Rgba([*v, *v, *v, 255]));
    }
    (left + code.width() / 2, top + code.height() / 2)
}

fn screen() -> RgbaImage {
    RgbaImage::from_pixel(1600, 1000, WHITE)
}

/// Draws one code on a screen, clicks its middle, returns (format, text).
fn click_on(format: F, text: &str, scale: i32) -> Option<(String, String)> {
    let mut s = screen();
    let (x, y) = paste(&mut s, &draw(format, text, scale), 300, 200);
    read_at(&s, x, y).map(|c| (c.format, c.text))
}

fn assert_reads(format: F, text: &str) {
    let got = click_on(format, text, 3);
    assert_eq!(got.map(|g| g.1).as_deref(), Some(text), "{format}");
}

#[test]
fn reads_2d_codes() {
    assert_reads(F::QRCode, "https://example.com/a?b=1&c=2");
    assert_reads(F::DataMatrix, "SN-0001-XYZ");
    assert_reads(F::Aztec, "BOARDING PASS 12A");
    assert_reads(F::PDF417, "PDF417 holds quite a lot of text");
    assert_reads(F::MicroQRCode, "12345");
}

#[test]
fn reads_1d_codes() {
    assert_reads(F::Code128, "ABC-000123");
    assert_reads(F::Code39, "ABC-1234");
    assert_reads(F::Code93, "CODE93");
    assert_reads(F::EAN13, "4006381333931");
    assert_reads(F::EAN8, "96385074");
    assert_reads(F::UPCA, "036000291452");
    assert_reads(F::ITF, "00012345678905");
}

#[test]
fn keeps_text_that_is_not_english() {
    assert_reads(F::QRCode, "नमस्ते 你好 Zürich 🙂");
}

#[test]
fn reads_codes_drawn_one_pixel_per_bar() {
    for (format, text) in [(F::QRCode, "tiny but fine"), (F::Code128, "TINY-1"), (F::DataMatrix, "tiny")] {
        let got = click_on(format, text, 1);
        assert_eq!(got.map(|g| g.1).as_deref(), Some(text), "{format}");
    }
}

#[test]
fn reads_light_codes_on_dark_backgrounds() {
    let mut s = RgbaImage::from_pixel(1600, 1000, Rgba([0, 0, 0, 255]));
    let mut code = draw(F::QRCode, "dark mode", 4);
    imageops::invert(&mut code);
    let (x, y) = paste(&mut s, &code, 500, 300);
    assert_eq!(read_at(&s, x, y).unwrap().text, "dark mode");
}

#[test]
fn reads_sideways_barcodes() {
    let mut s = screen();
    let (x, y) = paste(&mut s, &imageops::rotate90(&draw(F::Code128, "SIDEWAYS", 3)), 700, 200);
    assert_eq!(read_at(&s, x, y).unwrap().text, "SIDEWAYS");
}

#[test]
fn picks_the_code_that_was_clicked() {
    let mut s = screen();
    let spots: Vec<_> = (0..3)
        .map(|i| {
            let text = format!("LABEL-{i}");
            let at = paste(&mut s, &draw(F::QRCode, &text, 4), 200 + i * 130, 200);
            (at, text)
        })
        .collect();
    for ((x, y), text) in spots {
        assert_eq!(read_at(&s, x, y).unwrap().text, text);
    }
    assert_eq!(find_all(&s).len(), 3);
}

#[test]
fn reads_a_code_that_fills_the_screen() {
    let mut s = RgbaImage::from_pixel(3000, 2000, WHITE);
    let (x, y) = paste(&mut s, &draw(F::QRCode, "very big", 60), 200, 100);
    assert_eq!(read_at(&s, x, y).unwrap().text, "very big");
}

#[test]
fn clicking_away_from_a_code_finds_nothing() {
    let mut s = screen();
    paste(&mut s, &draw(F::QRCode, "over here", 4), 100, 100);
    assert_eq!(read_at(&s, 900, 700), None);
    assert_eq!(read_at(&s, 5000, 5000), None);
}

#[test]
fn clicking_near_the_screen_edge_is_safe() {
    let mut s = screen();
    paste(&mut s, &draw(F::QRCode, "corner", 3), 0, 0);
    assert_eq!(read_at(&s, 40, 40).unwrap().text, "corner");
    assert_eq!(read_at(&s, 1599, 999), None);
}

#[test]
fn raw_bytes_come_out_as_hex() {
    let code = zxingcpp::create(F::QRCode).from_slice([0u8, 1, 2, 0xFF]).expect("create");
    let picture = code.to_image_with(&zxingcpp::write().scale(4).add_quiet_zones(true)).expect("draw");
    let gray = GrayImage::from_raw(picture.width() as u32, picture.height() as u32, picture.data()).unwrap();
    let mut s = screen();
    let (x, y) = paste(&mut s, &gray, 300, 200);
    assert_eq!(read_at(&s, x, y).unwrap().text, "000102FF");
}

#[test]
fn reads_upc_e() {
    let mut s = screen();
    let (x, y) = paste(&mut s, &draw(F::UPCE, "01234565", 3), 300, 200);
    assert_eq!(read_at(&s, x, y).unwrap().text, "01234565");
}

/// The slowest case: a full Retina screen with nothing under the click.
#[test]
fn a_miss_on_a_large_screen_is_quick() {
    let mut s = RgbaImage::from_fn(3024, 1986, |x, y| {
        // Something busy, like a page of text, rather than plain white.
        let v = if (x / 3 * 7 + y / 9 * 13) % 11 < 4 && y % 24 < 14 { 40 } else { 250 };
        Rgba([v, v, v, 255])
    });
    paste(&mut s, &draw(F::QRCode, "elsewhere", 4), 100, 100);
    let start = std::time::Instant::now();
    assert_eq!(read_at(&s, 2000, 1500), None);
    let took = start.elapsed();
    println!("miss took {took:?}");
    assert!(took.as_millis() < 1500, "took {took:?}");
}
