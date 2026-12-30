//! Finding and reading codes in a picture of the screen.
//!
//! This module knows nothing about windows, shortcuts or the clipboard, so it
//! can be tested with plain images.

mod bent;
mod boxed;
mod closer;
mod find;
mod locate;
mod printed;
mod second;
mod sheet;
mod stop;
mod tally;
mod views;
#[cfg(target_os = "macos")]
mod vision;
#[cfg(target_os = "macos")]
use vision::text;
#[cfg(windows)]
mod windows_text;
#[cfg(windows)]
use windows_text as text;

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use image::{GrayImage, RgbaImage};
use serde::Serialize;
use zxingcpp::{BarcodeFormat, Binarizer, ContentType, ImageFormat, ImageView, TextMode};

pub use boxed::{read_in, Rectangle};
pub use find::{find_all, point_out, Outline};
use printed::Printed;
use sheet::Sheet;
pub use stop::Stop;
use tally::Tally;
use views::{Area, View, VIEWS};

/// Every format we look for. Left out on purpose: film-edge codes and the
/// 2- and 5-digit EAN add-ons, which mostly turn up as false hits in normal text.
const FORMATS: &[BarcodeFormat] = &[
    BarcodeFormat::EAN13,
    BarcodeFormat::EAN8,
    BarcodeFormat::UPCA,
    BarcodeFormat::UPCE,
    BarcodeFormat::Code128,
    BarcodeFormat::Code39,
    BarcodeFormat::Code93,
    BarcodeFormat::Codabar,
    BarcodeFormat::ITF,
    BarcodeFormat::DataBar,
    BarcodeFormat::QRCode,
    BarcodeFormat::MicroQRCode,
    BarcodeFormat::RMQRCode,
    BarcodeFormat::DataMatrix,
    BarcodeFormat::Aztec,
    BarcodeFormat::PDF417,
    BarcodeFormat::MaxiCode,
];

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Where the text of a code came from.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum Source {
    /// The code itself.
    Code,
    /// The number printed by the bars, proved right by its check digit.
    PrintedNumber,
    /// Text printed by the bars. Nothing proves it right, so ask to check it.
    PrintedText,
}

/// Clockwise from the code's own top left.
pub type Corners = [Point; 4];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Code {
    pub text: String,
    pub format: String,
    /// In image pixels.
    pub corners: Corners,
    pub source: Source,
}

impl Code {
    /// Distance in pixels from a point to the code; 0 when the point is on it.
    pub fn distance(&self, p: Point) -> f32 {
        if inside(&self.corners, p) {
            return 0.0;
        }
        (0..4)
            .map(|i| segment_distance(self.corners[i], self.corners[(i + 1) % 4], p))
            .fold(f32::INFINITY, f32::min)
    }

    /// The longest side, used to judge what counts as "clicking on" the code.
    fn size(&self) -> f32 {
        (0..4)
            .map(|i| length(self.corners[i], self.corners[(i + 1) % 4]))
            .fold(0.0, f32::max)
    }

    /// Near enough to be the code the user meant. Clicks can be a little off,
    /// and a barcode may be reported as a strip thinner than it looks.
    fn is_hit(&self, p: Point) -> bool {
        self.distance(p) <= (self.size() * 0.2).max(24.0)
    }

    /// Whether the format has strong error correction, so that anything read
    /// from it is right. That is every 2D format but the tiny kinds of QR code,
    /// which poor photos of ordinary ones were misread as.
    fn proves_itself(&self) -> bool {
        !["Micro QR", "rMQR"].iter().any(|name| self.format.contains(name)) && ["QR", "Data Matrix", "Aztec", "PDF417", "MaxiCode"].iter().any(|name| self.format.contains(name))
    }

    fn middle(&self) -> Point {
        let sum = |pick: fn(&Point) -> f32| self.corners.iter().map(pick).sum::<f32>() / 4.0;
        Point { x: sum(|p| p.x), y: sum(|p| p.y) }
    }
}

/// No new look is started after this long, so that a click is always answered
/// soon, even on a slow computer.
const TIME_LIMIT: Duration = Duration::from_secs(4);
/// The same for the text at a barcode. Computers without a fast graphics chip
/// need seconds for it, and then it is often the only thing that can be read.
const TEXT_TIME_LIMIT: Duration = Duration::from_secs(10);

/// How many looks come before reading the printed number.
const TEXT_AFTER: usize = 22;

/// How many looks come before the closer ones, and at how many places at most.
const CLOSER_AFTER: usize = 8;
const CLOSER_PLACES: usize = 3;

/// How many QR codes that make no sense are looked into. Most are the same code
/// with its corners placed a little differently.
const BENT_PLACES: usize = 6;

/// Which looks are for the likeliest bends, and how many bends make up a look.
const BENT_AFTER: [usize; 5] = [10, 13, 16, 19, 22];
const BENT_STEP: usize = 20;

/// Which looks are for the second reader. The first is a quick one.
const SECOND_AFTER: [usize; 3] = [12, 20, 24];

/// One piece of work in the search for a clicked code.
enum Look {
    Ours(&'static View),
    #[cfg(target_os = "macos")]
    AppleWide,
    #[cfg(target_os = "macos")]
    AppleWidest,
    /// The printed number, near or from twice as far.
    Text { far: bool },
    /// Something at the click that looks like a code, cut out in one of the ways.
    Closer { place: usize, way: usize },
    /// What the second reader makes of it.
    Second { thorough: bool, far: bool },
    /// QR codes that make no sense, bent back in some of the possible ways.
    Bent(Range<usize>),
}

/// The code the user clicked on, if there is one that can be read for certain.
pub fn read_at(image: &RgbaImage, x: u32, y: u32) -> Option<Code> {
    read_at_until(image, x, y, &Stop::default())
}

/// The same, unless it is stopped before that.
pub fn read_at_until(image: &RgbaImage, x: u32, y: u32, stop: &Stop) -> Option<Code> {
    if x >= image.width() || y >= image.height() {
        return None;
    }
    search(image, Point { x: x as f32, y: y as f32 }, TIME_LIMIT, stop)
}

fn search(image: &RgbaImage, click: Point, time: Duration, stop: &Stop) -> Option<Code> {
    let area = Area::new(image, click);
    let tally = Mutex::new(Tally::new(click));
    let bent = Mutex::new(Vec::new());

    let mut looks: Vec<Look> = [
        #[cfg(target_os = "macos")]
        Look::AppleWide,
        #[cfg(target_os = "macos")]
        Look::AppleWidest,
    ]
    .into_iter()
    .chain(VIEWS.iter().map(Look::Ours))
    .collect();
    // In between the others, as they all wait for the places to be found.
    for way in 0..closer::WAYS {
        looks.insert(CLOSER_AFTER + way * 2, Look::Closer { place: 0, way });
    }
    looks.extend((1..CLOSER_PLACES).flat_map(|place| (0..closer::WAYS).map(move |way| Look::Closer { place, way })));
    // Reading text is slow, so it waits until the easy codes have been settled.
    for (place, far) in [(TEXT_AFTER, false), (TEXT_AFTER + 1, true)] {
        looks.insert(place, Look::Text { far });
    }
    // The likeliest bends come early, so that a slow computer gets to them too.
    // Later all are tried, as more places may be known by then.
    for (i, place) in BENT_AFTER.into_iter().enumerate() {
        looks.insert(place, Look::Bent(i * BENT_STEP..(i + 1) * BENT_STEP));
    }
    for (place, (thorough, far)) in SECOND_AFTER.into_iter().zip([(false, false), (true, false), (true, true)]) {
        looks.insert(place, Look::Second { thorough, far });
    }
    looks.extend((0..bent::count()).step_by(BENT_STEP).map(|from| Look::Bent(from..(from + BENT_STEP).min(bent::count()))));

    // Several threads take the next look from the list until one of them
    // settles the answer, or the list or the time runs out.
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let done = stop.flag();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 12);
    std::thread::scope(|threads| {
        for _ in 0..workers {
            threads.spawn(|| {
                while !done.load(Ordering::Relaxed) && start.elapsed() < time {
                    let Some(look) = looks.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    match look {
                        Look::Ours(view) => {
                            let (sheet, limit) = area.look(view);
                            let (codes, unclear) = read_and_note(&sheet, limit);
                            tally.lock().unwrap().add(codes);
                            bent.lock().unwrap().extend(unclear);
                        }
                        Look::Closer { place, way } => {
                            if let Some(place) = area.places().get(*place) {
                                let (sheet, limit) = closer::look(area.widest(), place, *way);
                                let (codes, unclear) = read_and_note(&sheet, limit);
                                tally.lock().unwrap().add(codes);
                                bent.lock().unwrap().extend(unclear);
                            }
                        }
                        Look::Text { far } => {
                            // On a thread of its own, as nothing should wait for it
                            // once the code is read or the time is up.
                            let sheet = area.upright(*far).clone();
                            // A page of text can pass for bars from afar, but not close up.
                            let near = area.upright(false);
                            let on_bars = near.shows_bars() && near.bars().is_some();
                            let limit = if on_bars { TEXT_TIME_LIMIT.min(time * 3) } else { time };
                            let finished = done.clone();
                            let printed = on_its_own(move || read_printed(&sheet, &finished), || done.load(Ordering::Relaxed) || start.elapsed() > limit);
                            if let Some(printed) = printed {
                                tally.lock().unwrap().add_printed(printed);
                            }
                        }
                        Look::Second { thorough, far } => {
                            if !tally.lock().unwrap().has_code() {
                                let sheet = if *far { area.widest() } else { area.wide() }.clone();
                                let thorough = *thorough;
                                let opinions = on_its_own(move || second::read(&sheet, thorough), || done.load(Ordering::Relaxed) || start.elapsed() > time);
                                tally.lock().unwrap().add_opinions(opinions.unwrap_or_default());
                            }
                        }
                        Look::Bent(which) => {
                            let places = bent_places(&bent.lock().unwrap(), click);
                            if !places.is_empty() && !tally.lock().unwrap().has_code() {
                                let stop = || done.load(Ordering::Relaxed) || start.elapsed() > time;
                                let code = bent::read(&area, &places, which.clone(), stop);
                                tally.lock().unwrap().add(Vec::from_iter(code));
                            }
                        }
                        #[cfg(target_os = "macos")]
                        Look::AppleWide => {
                            let codes = read_with_apple(area.wide());
                            tally.lock().unwrap().add_trusted(codes);
                        }
                        #[cfg(target_os = "macos")]
                        Look::AppleWidest => {
                            let codes = read_with_apple(area.widest());
                            tally.lock().unwrap().add_trusted(codes);
                        }
                    }
                    if tally.lock().unwrap().is_settled() {
                        done.store(true, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    // Text that is still being read would only slow down the next click.
    done.store(true, Ordering::Relaxed);
    let tally = tally.into_inner().unwrap();
    tally.answer()
}

/// Does work that cannot be interrupted on a thread of its own, so that nothing
/// has to wait for it once it is no longer wanted, and nothing else is lost if
/// it fails.
fn on_its_own<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, is_unwanted: impl Fn() -> bool) -> Option<T> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || send.send(work()));
    while !is_unwanted() {
        match receive.recv_timeout(Duration::from_millis(10)) {
            Ok(result) => return Some(result),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
    None
}

/// Which of the QR codes that make no sense may be the clicked one, each once.
fn bent_places(all: &[Corners], click: Point) -> Vec<Corners> {
    let mut places: Vec<(Corners, f32)> = Vec::new();
    for &corners in all {
        let shape = Code { text: String::new(), format: String::new(), corners, source: Source::Code };
        let size = shape.size();
        let known = places.iter().any(|(other, _)| (0..4).all(|i| length(other[i], corners[i]) < size * 0.04));
        if size >= 40.0 && !known && inside(&corners, click) {
            places.push((corners, length(shape.middle(), click) / size));
        }
    }
    // People click near the middle.
    places.sort_by(|a, b| a.1.total_cmp(&b.1));
    places.into_iter().map(|(corners, _)| corners).take(BENT_PLACES).collect()
}

/// Gets the system's text reader going, which can take long the first time.
pub fn prepare() {
    let picture = zxingcpp::create(BarcodeFormat::EAN13)
        .from_str("4006381333931")
        .and_then(|code| code.to_image_with(&zxingcpp::write().scale(4).add_hrt(true).add_quiet_zones(true)));
    if let Ok(picture) = picture {
        let (width, height) = (picture.width() as u32, picture.height() as u32);
        if let Some(gray) = GrayImage::from_raw(width, height, picture.data()) {
            text::read(&gray);
        }
    }
}

/// Reads the number printed at a barcode that stands upright, or upside down.
/// The quick looks come first, as each can take half a second on a slow computer.
fn read_printed(sheet: &Sheet, done: &AtomicBool) -> Printed {
    let text = |picture: &GrayImage| if done.load(Ordering::Relaxed) { Vec::new() } else { text::read(picture) };
    let ways = [sheet, &sheet.turned(180.0)];
    let mut strips = Vec::new();
    for sheet in ways {
        let printed = printed::read_strip(sheet, text);
        if !printed.whole.is_empty() {
            return printed;
        }
        strips.push(printed);
    }
    let mut all = Printed::default();
    for (sheet, mut printed) in ways.into_iter().zip(strips) {
        if all.whole.is_empty() {
            printed::read_all(sheet, &mut printed, text);
        }
        all.add(printed);
    }
    all
}

fn read(sheet: &Sheet, limit: Binarizer) -> Vec<Code> {
    read_and_note(sheet, limit).0
}

/// The codes on the sheet, and where there are QR codes that make no sense.
fn read_and_note(sheet: &Sheet, limit: Binarizer) -> (Vec<Code>, Vec<Corners>) {
    let gray = &sheet.gray;
    let Ok(view) = ImageView::from_slice(gray.as_raw(), gray.width(), gray.height(), ImageFormat::Lum)
    else {
        return Default::default();
    };
    let barcodes = zxingcpp::read()
        .formats(FORMATS)
        .try_harder(true)
        .try_rotate(true)
        .try_invert(true)
        .try_downscale(true)
        .binarizer(limit)
        .text_mode(TextMode::Plain)
        .return_errors(true)
        .from(view)
        .unwrap_or_default();
    let (mut codes, mut unclear) = (Vec::new(), Vec::new());
    for barcode in &barcodes {
        let p = barcode.position();
        let corners = [p.top_left, p.top_right, p.bottom_right, p.bottom_left]
            .map(|p| sheet.on_screen(Point { x: p.x as f32, y: p.y as f32 }));
        if barcode.is_valid() {
            let (format, text) = contents(barcode);
            if !text.is_empty() {
                codes.push(Code { text, format, corners, source: Source::Code });
            }
        } else if barcode.format() == BarcodeFormat::QRCode {
            unclear.push(corners);
        }
    }
    (codes, unclear)
}

#[cfg(target_os = "macos")]
fn read_with_apple(sheet: &Sheet) -> Vec<Code> {
    vision::read(&sheet.gray)
        .into_iter()
        .map(|found| {
            let (format, text) = as_printed(found.format.into(), found.text);
            Code { text, format, corners: found.corners.map(|p| sheet.on_screen(p)), source: Source::Code }
        })
        .collect()
}

/// The code's format name and its text, matching what is printed on the label.
///
/// Codes that hold raw bytes rather than text are given as hexadecimal, since
/// the clipboard needs text.
fn contents(barcode: &zxingcpp::Barcode) -> (String, String) {
    let format = barcode.format();
    let bytes = barcode.bytes();
    if barcode.content_type() == ContentType::Binary || bytes.contains(&0) {
        return (format.to_string(), bytes.iter().map(|b| format!("{b:02X}")).collect());
    }

    // Reported in a long form; the label shows the 8 short digits.
    if format == BarcodeFormat::UPCE {
        let printed = barcode.extra_with_key("UPCE");
        if !printed.is_empty() {
            return (format.to_string(), printed);
        }
    }
    as_printed(format.to_string(), barcode.text())
}

/// A UPC-A label is an EAN-13 starting with 0, and prints only 12 digits.
fn as_printed(format: String, text: String) -> (String, String) {
    if matches!(format.as_str(), "EAN-13" | "UPC-A") && text.len() == 13 && text.starts_with('0') {
        return ("UPC-A".into(), text[1..].to_owned());
    }
    (format, text)
}

fn length(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn inside(corners: &[Point; 4], p: Point) -> bool {
    let mut positive = false;
    let mut negative = false;
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        positive |= cross > 0.0;
        negative |= cross < 0.0;
    }
    !(positive && negative)
}

fn segment_distance(a: Point, b: Point, p: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let squared = dx * dx + dy * dy;
    if squared == 0.0 {
        return length(a, p);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / squared).clamp(0.0, 1.0);
    length(Point { x: a.x + t * dx, y: a.y + t * dy }, p)
}
