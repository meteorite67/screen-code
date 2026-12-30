//! The printed thing in the photo: a product with a label with a code on it.

use image::{imageops, GrayImage, Luma, Rgb, RgbImage};
use zxingcpp::BarcodeFormat;

use crate::chance::{hash, Chance};

/// How finely the print is drawn: dots for each narrowest bar or square.
pub const DOTS: u32 = 6;

pub struct Print {
    pub format: BarcodeFormat,
    pub text: String,
    /// The product with the label on it.
    pub picture: RgbImage,
    /// Where on the picture the middle of the code is, in dots.
    pub middle: (f32, f32),
    /// The code alone, one pixel for each square. Barcodes are 1 high.
    pub squares: GrayImage,
    /// Width and height of the code (without its number), in squares.
    pub size: (f32, f32),
    pub paper: Rgb<u8>,
    pub ink: Rgb<u8>,
}

pub const BARCODES: [BarcodeFormat; 10] = {
    use BarcodeFormat::*;
    [EAN13, Code128, UPCA, EAN13, ITF, Code128, EAN8, EAN13, Code39, Code128]
};
pub const SQUARE_CODES: [BarcodeFormat; 10] = {
    use BarcodeFormat::*;
    [QRCode, DataMatrix, QRCode, PDF417, QRCode, QRCode, Aztec, QRCode, DataMatrix, QRCode]
};

pub fn is_barcode(format: BarcodeFormat) -> bool {
    BARCODES.contains(&format)
}

fn is_product_number(format: BarcodeFormat) -> bool {
    matches!(format, BarcodeFormat::EAN13 | BarcodeFormat::EAN8 | BarcodeFormat::UPCA)
}

/// Two lists of photos must not share any contents, so each has its own half
/// of all possible texts.
fn text_for(format: BarcodeFormat, half: u64, chance: &mut Chance) -> String {
    loop {
        let text = any_text(format, chance);
        if hash(&text) % 2 == half {
            return text;
        }
    }
}

fn digits(count: usize, chance: &mut Chance) -> String {
    (0..count).map(|_| char::from(b'0' + chance.below(10) as u8)).collect()
}

fn letters(count: usize, chance: &mut Chance) -> String {
    (0..count).map(|_| char::from(b"ABCDEFGHJKLMNPRSTUVWXYZ0123456789"[chance.below(33)])).collect()
}

/// Adds the last digit of a product number, which proves the others.
fn with_check_digit(number: String) -> String {
    let sum: u32 = number.bytes().rev().enumerate().map(|(i, digit)| (digit - b'0') as u32 * if i % 2 == 0 { 3 } else { 1 }).sum();
    format!("{number}{}", (10 - sum % 10) % 10)
}

const WORDS: [&str; 24] = [
    "Net weight 250 g", "Keep dry", "Best before end", "Batch", "Store in a cool place", "Made in EU", "Ingredients: water, salt", "Item no.",
    "Quantity 12", "Size M", "Fragile", "Serial number", "Warehouse B", "Return within 30 days", "Not for resale", "Shake well before use",
    "Energy 1046 kJ", "Lot", "Recycle me", "Rated 5 V 2 A", "Tear here", "This side up", "Scan for more", "Priority",
];

fn any_text(format: BarcodeFormat, chance: &mut Chance) -> String {
    let start = chance.pick(&["400", "590", "871", "501", "76", "93", "36", "80", "978", "489"]);
    match format {
        BarcodeFormat::EAN13 => with_check_digit(format!("{start}{}", digits(12 - start.len(), chance))),
        BarcodeFormat::UPCA => with_check_digit(format!("{}{}", chance.pick(&["0", "6", "7", "8"]), digits(10, chance))),
        BarcodeFormat::EAN8 => with_check_digit(format!("{}{}", chance.pick(&["4", "5", "9"]), digits(6, chance))),
        BarcodeFormat::ITF => with_check_digit(format!("{}{}", chance.pick(&["1", "0", "3"]), digits(12, chance))),
        BarcodeFormat::Code39 => format!("{}-{}", letters(3, chance), digits(4, chance)),
        BarcodeFormat::Code128 => match chance.below(4) {
            0 => format!("LOT-{}", letters(6, chance)),
            1 => format!("00{}", digits(18, chance)),
            2 => format!("{}{}", letters(2, chance), digits(9, chance)),
            _ => format!("{} {}/{}", letters(4, chance), digits(3, chance), digits(2, chance)),
        },
        BarcodeFormat::DataMatrix => match chance.below(3) {
            0 => format!("SN{}", digits(10, chance)),
            1 => format!("{}-{}-{}", letters(4, chance), digits(6, chance), letters(5, chance)),
            _ => format!("01{}17{}10{}", digits(14, chance), digits(6, chance), letters(7, chance)),
        },
        BarcodeFormat::PDF417 => format!("{} {} {} {}", letters(8, chance), digits(8, chance), letters(12, chance), digits(9, chance)),
        BarcodeFormat::Aztec => format!("M1{} {}{} {}", letters(12, chance), letters(6, chance), digits(4, chance), digits(chance_length(chance, 3, 30), chance)),
        _ => match chance.below(6) {
            0 => format!("https://example.com/p/{}", letters(6, chance)),
            1 => format!("https://www.example.org/products/{}?ref={}&lang=en", digits(6, chance), letters(10, chance)),
            2 => format!("WIFI:T:WPA;S:Guest-{};P:{};;", letters(4, chance), letters(12, chance)),
            3 => format!("{}{}", letters(3, chance), digits(9, chance)),
            4 => format!("https://example.net/t?id={}&s={}&k={}", digits(12, chance), letters(20, chance), letters(40, chance)),
            _ => format!("{{\"part\":\"{}\",\"lot\":\"{}\",\"made\":\"20{}-0{}-1{}\"}}", letters(8, chance), letters(6, chance), digits(2, chance), chance.below(9) + 1, chance.below(10)),
        },
    }
}

fn chance_length(chance: &mut Chance, shortest: usize, longest: usize) -> usize {
    shortest + chance.below(longest - shortest)
}

fn draw(format: BarcodeFormat, text: &str, options: &str, scale: i32, number: bool) -> GrayImage {
    let writer = zxingcpp::write().scale(scale).add_quiet_zones(false).add_hrt(number);
    let picture = zxingcpp::create(format).options(options).from_str(text).and_then(|code| code.to_image_with(&writer)).expect("a code");
    GrayImage::from_raw(picture.width() as u32, picture.height() as u32, picture.data()).expect("its size")
}

fn is_dark(pixel: &Luma<u8>) -> bool {
    pixel.0[0] < 128
}

/// The first and last place, left to right and top to bottom, with ink.
fn inked(picture: &GrayImage) -> (u32, u32, u32, u32) {
    let (mut left, mut top, mut right, mut bottom) = (picture.width(), picture.height(), 0, 0);
    for (x, y, pixel) in picture.enumerate_pixels() {
        if is_dark(pixel) {
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
        }
    }
    (left, top, right.max(left + 1), bottom.max(top + 1))
}

/// A line of printed words. The barcode writer can print words below a barcode,
/// so that is where they are taken from.
fn words(text: &str, height: u32) -> GrayImage {
    let picture = draw(BarcodeFormat::Code128, text, "", 6, true);
    let same_as_first = |y: u32| (0..picture.width()).all(|x| picture.get_pixel(x, y) == picture.get_pixel(x, 0));
    let bars = (0..picture.height()).find(|&y| !same_as_first(y)).unwrap_or(0);
    let below = imageops::crop_imm(&picture, 0, bars, picture.width(), picture.height() - bars).to_image();
    let (left, top, right, bottom) = inked(&below);
    let line = imageops::crop_imm(&below, left, top, right - left, bottom - top).to_image();
    let width = (line.width() * height / line.height()).max(1);
    imageops::resize(&line, width, height, imageops::FilterType::Triangle)
}

fn blend(from: Rgb<u8>, to: Rgb<u8>, share: f32) -> Rgb<u8> {
    Rgb(std::array::from_fn(|i| (from.0[i] as f32 * (1.0 - share) + to.0[i] as f32 * share).round() as u8))
}

/// Prints a black and white picture in the given colours.
fn stamp(onto: &mut RgbImage, picture: &GrayImage, left: i64, top: i64, ink: Rgb<u8>) {
    for (x, y, &Luma([level])) in picture.enumerate_pixels() {
        let (x, y) = (left + x as i64, top + y as i64);
        if level < 250 && x >= 0 && y >= 0 && x < onto.width() as i64 && y < onto.height() as i64 {
            let under = *onto.get_pixel(x as u32, y as u32);
            onto.put_pixel(x as u32, y as u32, blend(ink, under, level as f32 / 255.0));
        }
    }
}

fn fill(onto: &mut RgbImage, left: i64, top: i64, width: u32, height: u32, colour: Rgb<u8>) {
    let block = RgbImage::from_pixel(width, height, colour);
    imageops::replace(onto, &block, left, top);
}

const PRODUCTS: [[u8; 3]; 9] =
    [[178, 142, 100], [232, 230, 225], [60, 62, 68], [196, 60, 48], [44, 86, 140], [226, 180, 52], [120, 150, 110], [205, 208, 212], [30, 30, 32]];

pub fn print(format: BarcodeFormat, half: u64, chance: &mut Chance) -> Print {
    let text = text_for(format, half, chance);
    let options = match format {
        BarcodeFormat::QRCode => format!("ecLevel={}", chance.pick(&["L", "L", "M", "M", "M", "Q", "Q", "H"])),
        BarcodeFormat::DataMatrix => "forceSquare=true".into(),
        BarcodeFormat::PDF417 => format!("columns={},ecLevel={}", 3 + chance.below(4), 2 + chance.below(3)),
        _ => String::new(),
    };
    let barcode = is_barcode(format);
    let mut squares = draw(format, &text, &options, 1, false);
    let mut code = draw(format, &text, &options, DOTS as i32, barcode);
    let mut left = 0;
    let mut bars_height = squares.height() * DOTS;
    if barcode {
        // A number can stick out on the left of its bars.
        left = (0..code.width()).find(|&x| is_dark(code.get_pixel(x, 0))).unwrap_or(0);
        // Shops make bars much lower than the standard says.
        let same_as_first = |y: u32| (0..squares.width()).all(|x| is_dark(code.get_pixel(left + x * DOTS + DOTS / 2, y)) == is_dark(squares.get_pixel(x, 0)));
        bars_height = (0..code.height()).find(|&y| !same_as_first(y)).unwrap_or(code.height());
        let wanted = ((squares.width() * DOTS) as f32 * chance.between(0.22, 0.6)) as u32;
        let cut = bars_height.saturating_sub(wanted);
        code = imageops::crop_imm(&code, 0, cut, code.width(), code.height() - cut).to_image();
        bars_height -= cut;
        squares = imageops::crop_imm(&squares, 0, 0, squares.width(), 1).to_image();
        // Product numbers have their own way of printing; the others are plain words.
        if !is_product_number(format) {
            code = imageops::crop_imm(&code, left, 0, squares.width() * DOTS, bars_height).to_image();
            left = 0;
        }
    }
    let (code_width, code_height) = (squares.width() * DOTS, bars_height);

    let paper = Rgb(chance.pick(&[[240, 240, 238], [232, 230, 222], [246, 246, 246], [236, 236, 240], [228, 214, 184]]));
    let ink = Rgb(chance.pick(&[[34, 34, 36], [48, 46, 46], [26, 26, 30], [60, 58, 56], [30, 40, 84]]));
    let side = code_width.max(code_height);
    // The label: words above, the code with its number, words below.
    let quiet = DOTS * if barcode { 11 } else { 3 + chance.below(3) as u32 };
    let line_height = (side / 14).max(DOTS * 3);
    let (above, below) = (chance.below(4) as u32, chance.below(3) as u32);
    let number_height = if is_product_number(format) { code.height() - code_height } else { line_height * 3 / 2 };
    let row = |line: u32| line * line_height * 3 / 2;
    let label_width = code_width.max(line_height * 9) + 2 * quiet;
    let (over, under) = (quiet.min(DOTS * 5) + row(above), number_height + quiet.min(DOTS * 5) + row(below));

    let roomy = chance.between(2.6, 5.0);
    let width = ((side as f32 * roomy) as u32).max(label_width * 5 / 4);
    let height = ((side as f32 * roomy * 0.85) as u32).max(code_height + 2 * over.max(under) + DOTS * 8);
    let mut picture = RgbImage::from_pixel(width, height, Rgb(chance.pick(&PRODUCTS)));
    let (middle_x, middle_y) = (width / 2, height / 2);
    // Blocks of colour and words on the product itself.
    for _ in 0..chance.below(8) {
        let (w, h) = (side as f32 * chance.between(0.3, 1.6), side as f32 * chance.between(0.1, 0.8));
        let at = (width as f32 * chance.between(-0.1, 0.9), height as f32 * chance.between(-0.1, 0.9));
        fill(&mut picture, at.0 as i64, at.1 as i64, w as u32, h as u32, Rgb(chance.pick(&PRODUCTS)));
    }
    for _ in 0..3 + chance.below(12) {
        let line = words(chance.pick(&WORDS), (side as f32 * chance.between(0.05, 0.16)) as u32);
        let at = (width as f32 * chance.between(-0.05, 0.8), height as f32 * chance.between(0.0, 0.95));
        let ink = Rgb(chance.pick(&[[20, 20, 20], [245, 245, 245], [150, 30, 30]]));
        stamp(&mut picture, &line, at.0 as i64, at.1 as i64, ink);
    }

    let (label_left, code_top) = (middle_x - label_width / 2, middle_y - code_height / 2);
    let label_top = code_top - over;
    fill(&mut picture, label_left as i64, label_top as i64, label_width, over + code_height + under, paper);
    for line in 0..above {
        let line_of_words = words(chance.pick(&WORDS), line_height);
        stamp(&mut picture, &line_of_words, (label_left + quiet) as i64, (label_top + DOTS * 2 + row(line)) as i64, ink);
    }
    for line in 0..below {
        let line_of_words = words(chance.pick(&WORDS), line_height);
        stamp(&mut picture, &line_of_words, (label_left + quiet) as i64, (code_top + code_height + number_height + DOTS * 3 + row(line)) as i64, ink);
    }
    let code_left = middle_x - code_width / 2;
    stamp(&mut picture, &code, code_left as i64 - left as i64, code_top as i64, ink);
    if !is_product_number(format) {
        let shown = if text.len() <= 26 { text.clone() } else { format!("No. {}", digits(7, chance)) };
        let line = words(&shown, line_height);
        let at = middle_x as i64 - line.width() as i64 / 2;
        stamp(&mut picture, &line, at, (code_top + code_height + line_height / 2) as i64, ink);
    }

    Print {
        format,
        text,
        picture,
        middle: ((code_left + code_width / 2) as f32, (code_top + code_height / 2) as f32),
        size: (squares.width() as f32, code_height as f32 / DOTS as f32),
        squares,
        paper,
        ink,
    }
}
