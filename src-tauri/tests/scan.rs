//! Draws real codes onto pretend screens and checks that a click reads them.

use image::{imageops, GrayImage, Luma, Rgba, RgbaImage};
use screen_code::scan::{find_all, prepare, read_at, Source};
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

/// A grey photo-like background with the code drawn the way `warp` says:
/// it gives, for each point of the photo, the point of the flat code there.
fn photo_of(code: &GrayImage, warp: impl Fn(f32, f32) -> (f32, f32)) -> RgbaImage {
    RgbaImage::from_fn(1600, 1000, |x, y| {
        let (u, v) = warp(x as f32 - 800.0, y as f32 - 500.0);
        let (u, v) = (u + code.width() as f32 / 2.0, v + code.height() as f32 / 2.0);
        let inside = u >= 0.0 && v >= 0.0 && u < code.width() as f32 && v < code.height() as f32;
        let v = if inside { code.get_pixel(u as u32, v as u32).0[0] } else { 200 };
        Rgba([v, v, v, 255])
    })
}

/// The same speckle every time, so a failure can be repeated.
fn add_noise(photo: &mut RgbaImage, amount: i32) {
    let mut seed = 12345u32;
    for pixel in photo.pixels_mut() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed >> 16) as i32 % (2 * amount + 1) - amount;
        for channel in &mut pixel.0[..3] {
            *channel = (*channel as i32 + noise).clamp(0, 255) as u8;
        }
    }
}

fn assert_middle_reads(photo: &RgbaImage, text: &str) {
    assert_eq!(read_at(photo, 800, 500).map(|c| c.text).as_deref(), Some(text));
}

#[test]
fn reads_barcodes_on_a_tilted_photo() {
    let code = draw(F::EAN13, "4006381333931", 4);
    for degrees in [20f32, 45.0, 75.0, 160.0] {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let mut photo = photo_of(&code, |x, y| (x * cos + y * sin, y * cos - x * sin));
        add_noise(&mut photo, 25);
        assert_middle_reads(&photo, "4006381333931");
    }
}

#[test]
fn reads_blurred_and_noisy_codes() {
    // 6 pixels per bar or square, so half of one is lost to blur at 3. That is
    // about the limit for 2D codes; barcodes can be averaged along their bars.
    let codes = [
        (F::EAN13, "4006381333931", 4.0),
        (F::QRCode, "https://example.com/blurred", 3.0),
        (F::DataMatrix, "BLURRED-1", 3.0),
    ];
    for (format, text, blur) in codes {
        let photo = photo_of(&draw(format, text, 6), |x, y| (x, y));
        let mut photo = imageops::blur(&photo, blur);
        add_noise(&mut photo, 15);
        assert_middle_reads(&photo, text);
    }
}

#[test]
fn reads_codes_wrapped_around_a_bottle() {
    // Seen from the front, a bottle of this radius squeezes its sides.
    let around = |radius: f32| move |x: f32, y: f32| ((x / radius).clamp(-1.0, 1.0).asin() * radius, y);
    let photo = photo_of(&draw(F::EAN13, "4006381333931", 4), around(260.0));
    assert_middle_reads(&photo, "4006381333931");
    let photo = photo_of(&draw(F::QRCode, "https://example.com/bottle", 8), around(260.0));
    assert_middle_reads(&photo, "https://example.com/bottle");
}

#[test]
fn reads_codes_seen_from_the_side() {
    let code = draw(F::QRCode, "https://example.com/side", 10);
    let photo = photo_of(&code, |x, y| {
        let depth = 1.0 + x / 900.0;
        (x * 2.0 / depth, y / depth)
    });
    assert_middle_reads(&photo, "https://example.com/side");
}

#[test]
fn reads_dark_photos_with_a_bright_spot() {
    let mut photo = photo_of(&draw(F::QRCode, "https://example.com/dark", 8), |x, y| (x, y));
    for (x, y, pixel) in photo.enumerate_pixels_mut() {
        let far = (x as f32 - 880.0).hypot(y as f32 - 430.0);
        let light = 0.12 + 0.88 * (-far * far / 9000.0).exp();
        for channel in &mut pixel.0[..3] {
            *channel = (*channel as f32 * light) as u8;
        }
    }
    add_noise(&mut photo, 3);
    assert_middle_reads(&photo, "https://example.com/dark");
}

#[test]
fn reads_scratched_and_stained_codes() {
    let mut photo = photo_of(&draw(F::QRCode, "https://example.com/worn", 9), |x, y| (x, y));
    let mut barcode = photo_of(&draw(F::Code128, "WORN-LABEL", 4), |x, y| (x, y));
    for picture in [&mut photo, &mut barcode] {
        for (x, y, pixel) in picture.enumerate_pixels_mut() {
            let scratch = (x + 3 * y) % 170 < 4;
            let stain = (x as f32 - 850.0).hypot(y as f32 - 545.0) < 14.0;
            if scratch {
                *pixel = Rgba([235, 235, 235, 255]);
            } else if stain {
                *pixel = Rgba([70, 60, 50, 255]);
            }
        }
    }
    assert_middle_reads(&photo, "https://example.com/worn");
    assert_middle_reads(&barcode, "WORN-LABEL");
}

/// Someone zoomed in on a photo: blurred, and wider than half the screen.
#[test]
fn reads_large_blurred_barcodes() {
    let mut photo = photo_of(&draw(F::EAN13, "4006381333931", 13), |x, y| (x, y));
    photo = imageops::blur(&photo, 8.0);
    add_noise(&mut photo, 10);
    assert_middle_reads(&photo, "4006381333931");
}

/// A barcode with its number printed below it, as on a product.
fn label(text: &str) -> GrayImage {
    let options = zxingcpp::write().scale(5).add_quiet_zones(true).add_hrt(true);
    let picture = zxingcpp::create(F::EAN13).from_str(text).and_then(|code| code.to_image_with(&options)).unwrap();
    GrayImage::from_raw(picture.width() as u32, picture.height() as u32, picture.data()).unwrap()
}

/// A label with text that has no check digit. `shown` is what is still legible.
fn plain_label(text: &str, shown: std::ops::Range<f32>) -> GrayImage {
    let options = zxingcpp::write().scale(4).add_quiet_zones(true).add_hrt(true);
    let picture = zxingcpp::create(F::Code128).from_str(text).and_then(|code| code.to_image_with(&options)).unwrap();
    let mut label = GrayImage::from_raw(picture.width() as u32, picture.height() as u32, picture.data()).unwrap();
    let (width, height) = label.dimensions();
    for y in height * 22 / 25..height {
        for x in 0..width {
            if !shown.contains(&(x as f32 / width as f32)) {
                label.put_pixel(x, y, Luma([255]));
            }
        }
    }
    label
}

/// Makes the bars of a label unreadable, but leaves its number alone.
fn ruin_bars(label: &mut GrayImage, blur: f32) {
    // The number starts at about 88% of the height.
    let bars = label.height() * 22 / 25;
    let smudged = imageops::blur(label, blur);
    for y in 0..bars {
        for x in 0..label.width() {
            label.put_pixel(x, y, *smudged.get_pixel(x, y));
        }
    }
}

#[test]
fn reads_the_printed_number_when_the_bars_are_ruined() {
    prepare();
    let mut ruined = label("4006381333931");
    ruin_bars(&mut ruined, 11.0);
    let mut s = screen();
    let (x, y) = paste(&mut s, &ruined, 300, 200);
    let upright = read_at(&s, x, y);
    let mut s = screen();
    let (x, y) = paste(&mut s, &imageops::rotate180(&ruined), 300, 200);
    for (way, code) in [("upright", upright), ("upside down", read_at(&s, x, y))] {
        match code {
            Some(code) => {
                assert_eq!((code.text.as_str(), code.source), ("4006381333931", Source::PrintedNumber), "{way}")
            }
            // Windows overlooks the first digit in this coarse lettering. It
            // does read most product numbers in photos.
            None if cfg!(windows) => {}
            None => panic!("nothing read {way}"),
        }
    }
}

/// Puts bars of one width in place of those that say something.
fn replace_bars(label: &mut GrayImage) {
    let bars = label.height() * 22 / 25;
    let ink = |x: u32| (0..bars).any(|y| label.get_pixel(x, y)[0] < 100);
    let (first, last) = ((0..label.width()).find(|x| ink(*x)).unwrap(), (0..label.width()).rfind(|x| ink(*x)).unwrap());
    let top = (0..bars).find(|y| (first..last).any(|x| label.get_pixel(x, *y)[0] < 100)).unwrap();
    for y in top..bars {
        for x in first..=last {
            let v = if (x - first) % 12 < 6 { 30 } else { 255 };
            if label.get_pixel(x, y)[0] < 100 || y < bars * 9 / 10 {
                label.put_pixel(x, y, Luma([v]));
            }
        }
    }
}

#[test]
fn printed_text_without_a_check_digit_is_marked_as_such() {
    prepare();
    let read = |mut label: GrayImage| {
        replace_bars(&mut label);
        // As in a photo. Windows reads no text next to stripes this sharp.
        ruin_bars(&mut label, 3.5);
        let mut s = screen();
        let (x, y) = paste(&mut s, &label, 300, 200);
        read_at(&s, x, y)
    };
    let code = read(plain_label("SN-204817", 0.0..1.0)).expect("the text");
    assert_eq!((code.text.as_str(), code.source), ("SN-204817", Source::PrintedText));
    // With half of it gone, nobody could tell that something is missing.
    assert_eq!(read(plain_label("SN-204817", 0.0..0.5)), None);
    assert_eq!(read(plain_label("SN-204817", 0.5..1.0)), None);
}

#[test]
fn a_printed_number_belongs_only_to_its_own_bars() {
    prepare();
    // Two labels, one above the other. The top one has lost its number too.
    let mut top = label("4006381333931");
    ruin_bars(&mut top, 11.0);
    let height = top.height();
    for y in height * 22 / 25..height {
        for x in 0..top.width() {
            top.put_pixel(x, y, Luma([255]));
        }
    }
    let mut s = screen();
    let click = paste(&mut s, &top, 300, 100);
    paste(&mut s, &label("9780201379624"), 300, 100 + height);
    assert_eq!(read_at(&s, click.0, click.1), None);

    // A QR code nobody can read, just above a product number.
    let mut s = screen();
    let qr = imageops::blur(&draw(F::QRCode, "unreadable", 8), 12.0);
    let click = paste(&mut s, &qr, 320, 100);
    paste(&mut s, &label("9780201379624"), 300, 100 + qr.height());
    assert_eq!(read_at(&s, click.0, click.1), None);
}

/// Bends a picture as if it were stuck on a bottle: level lines sag in the middle.
fn sagging(code: &GrayImage, depth: f32) -> GrayImage {
    let (width, height) = code.dimensions();
    GrayImage::from_fn(width, height + depth as u32, |x, y| {
        let from_middle = (x as f32 / width as f32) * 2.0 - 1.0;
        let y = y as f32 - depth * (1.0 - from_middle * from_middle);
        if y < 0.0 || y >= height as f32 { Luma([255]) } else { *code.get_pixel(x, y as u32) }
    })
}

#[test]
fn reads_a_qr_code_around_a_bottle() {
    for depth in [20.0, 36.0, 60.0] {
        let bent = sagging(&draw(F::QRCode, "https://example.com/bottle", 8), depth);
        for (way, code) in [("standing", imageops::rotate90(&bent)), ("lying", bent)] {
            let mut s = screen();
            let (x, y) = paste(&mut s, &code, 200, 150);
            let text = read_at(&s, x, y).map(|code| code.text);
            assert_eq!(text.as_deref(), Some("https://example.com/bottle"), "sagging {depth}, {way}");
        }
    }
}

/// Copying a wrong number is worse than copying nothing.
#[test]
fn never_guesses_a_barcode_that_is_too_blurred() {
    for text in ["4006381333931", "9780201379624", "5901234123457", "0036000291452"] {
        for blur in [6.0, 8.0, 10.0, 14.0] {
            let mut photo = imageops::blur(&photo_of(&draw(F::EAN13, text, 4), |x, y| (x, y)), blur);
            add_noise(&mut photo, 10);
            if let Some(code) = read_at(&photo, 800, 500) {
                // A UPC-A is an EAN-13 with a 0 in front, which is not printed.
                assert_eq!(code.text, text.strip_prefix('0').unwrap_or(text), "blur {blur}");
            }
        }
    }
}
