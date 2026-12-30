//! The different ways of looking at a click.
//!
//! No single clean-up suits every bad photo: what rescues a blurry barcode
//! ruins a dim QR code. So the area is read many ways and the results compared.
//! This list was chosen by trying about 150 ways on 610 real photos and keeping
//! the smallest set that read the most; `examples/photos.rs` measures it.

use std::sync::OnceLock;

use image::RgbaImage;
use zxingcpp::Binarizer;

use super::locate::{self, Place};
use super::sheet::Sheet;
use super::{Corners, Point};

pub struct View {
    /// Start from twice the area at half the size, for codes shown large.
    far: bool,
    /// How far from the click to look, in pixels.
    reach: u32,
    /// Turn the bars nearest the click upright, and average along them this far.
    bars: Option<usize>,
    /// Resize across and down.
    size: (f32, f32),
    /// Turn by this many degrees.
    turn: f32,
    clean: Clean,
    /// One dark/light limit for the whole picture instead of one per area.
    single_limit: bool,
}

#[derive(Clone, Copy)]
enum Clean {
    No,
    Even(usize),
    Sharpen(usize, f32),
}
use Clean::{Even, Sharpen};

const NEAR: u32 = 150;
const MIDDLE: u32 = 300;
const WIDE: u32 = 600;
const WIDEST: u32 = 1200;

const HALF: (f32, f32) = (0.5, 0.5);
const DOUBLE: (f32, f32) = (2.0, 2.0);
const TRIPLE: (f32, f32) = (3.0, 3.0);
/// Spreads the bars out and drops height that only costs time.
const SPREAD: (f32, f32) = (1.5, 0.5);

const PLAIN: View =
    View { far: false, reach: WIDE, bars: None, size: (1.0, 1.0), turn: 0.0, clean: Clean::No, single_limit: false };

/// Quick ones first: most codes are settled before the slow ones start.
pub const VIEWS: &[View] = &[
    View { reach: MIDDLE, ..PLAIN },
    View { size: HALF, ..PLAIN },
    PLAIN,
    View { far: true, size: HALF, clean: Even(15), single_limit: true, ..PLAIN },
    // Large codes with very fine detail, which shrinking would blur away.
    View { reach: WIDEST, ..PLAIN },
    View { reach: NEAR, size: TRIPLE, clean: Even(30), ..PLAIN },
    View { size: HALF, clean: Even(15), single_limit: true, ..PLAIN },
    View { bars: Some(20), clean: Sharpen(8, 4.0), ..PLAIN },
    View { far: true, bars: Some(4), ..PLAIN },
    View { bars: Some(4), size: SPREAD, clean: Sharpen(8, 4.0), ..PLAIN },
    View { far: true, bars: Some(4), size: SPREAD, clean: Sharpen(8, 4.0), ..PLAIN },
    View { far: true, clean: Sharpen(8, 3.0), ..PLAIN },
    View { reach: NEAR, size: TRIPLE, clean: Sharpen(4, 4.0), ..PLAIN },
    View { bars: Some(10), size: SPREAD, clean: Sharpen(8, 4.0), ..PLAIN },
    View { far: true, bars: Some(10), size: SPREAD, clean: Sharpen(8, 4.0), ..PLAIN },
    View { bars: Some(20), size: SPREAD, clean: Sharpen(8, 4.0), ..PLAIN },
    View { far: true, bars: Some(20), size: SPREAD, clean: Sharpen(8, 4.0), ..PLAIN },
    View { bars: Some(20), clean: Sharpen(4, 3.0), ..PLAIN },
    View { far: true, bars: Some(20), clean: Sharpen(4, 3.0), ..PLAIN },
    View { reach: MIDDLE, size: DOUBLE, clean: Sharpen(4, 4.0), ..PLAIN },
    View { far: true, reach: MIDDLE, size: DOUBLE, clean: Sharpen(4, 4.0), ..PLAIN },
    View { size: HALF, clean: Even(30), single_limit: true, ..PLAIN },
    View { far: true, size: HALF, clean: Even(30), single_limit: true, ..PLAIN },
    View { far: true, size: (0.35, 0.35), ..PLAIN },
    View { far: true, reach: NEAR, size: TRIPLE, clean: Even(30), ..PLAIN },
    View { far: true, reach: NEAR, size: TRIPLE, clean: Sharpen(4, 4.0), ..PLAIN },
    View { far: true, size: (0.5, 0.25), ..PLAIN },
    View { reach: NEAR, size: DOUBLE, ..PLAIN },
    View { far: true, reach: NEAR, size: DOUBLE, ..PLAIN },
    View { single_limit: true, ..PLAIN },
    View { far: true, single_limit: true, ..PLAIN },
    View { size: HALF, turn: -15.0, ..PLAIN },
    View { far: true, size: HALF, turn: -15.0, ..PLAIN },
    View { far: true, size: HALF, turn: -30.0, clean: Sharpen(4, 3.0), ..PLAIN },
    View { far: true, size: HALF, turn: 15.0, clean: Sharpen(4, 3.0), ..PLAIN },
    View { clean: Sharpen(4, 2.0), ..PLAIN },
];

/// The area around a click, with the shared preparation done only once.
pub struct Area<'a> {
    screen: &'a RgbaImage,
    click: Point,
    near: Base,
    far: Base,
    widest: OnceLock<Sheet>,
    places: OnceLock<Vec<Place>>,
}

#[derive(Default)]
struct Base {
    wide: OnceLock<Sheet>,
    upright: OnceLock<Sheet>,
}

impl<'a> Area<'a> {
    pub fn new(screen: &'a RgbaImage, click: Point) -> Self {
        Self { screen, click, near: Base::default(), far: Base::default(), widest: OnceLock::new(), places: OnceLock::new() }
    }

    pub fn wide(&self) -> &Sheet {
        self.near.wide.get_or_init(|| Sheet::around(self.screen, self.click, WIDE))
    }

    pub fn widest(&self) -> &Sheet {
        self.widest.get_or_init(|| Sheet::around(self.screen, self.click, WIDEST))
    }

    /// What looks like a code at the click, the likeliest first, in pixels of
    /// the widest sheet.
    pub fn places(&self) -> &[Place] {
        self.places.get_or_init(|| locate::near(&self.widest().gray, self.widest().focus()))
    }

    /// The sheet to look at a code on: the sharper one, if all of it is there.
    pub fn showing(&self, corners: &Corners) -> &Sheet {
        let wide = self.wide();
        let on_it = |p: &Point| {
            let p = wide.on_sheet(*p);
            p.x >= 0.0 && p.y >= 0.0 && p.x < wide.gray.width() as f32 && p.y < wide.gray.height() as f32
        };
        if corners.iter().all(on_it) { wide } else { self.far() }
    }

    fn far(&self) -> &Sheet {
        self.far.wide.get_or_init(|| self.widest().resized(0.5, 0.5))
    }

    /// The area with the bars nearest the click standing upright.
    pub fn upright(&self, far: bool) -> &Sheet {
        let (base, wide) = if far { (&self.far, self.far()) } else { (&self.near, self.wide()) };
        base.upright.get_or_init(|| wide.upright())
    }

    pub fn look(&self, view: &View) -> (Sheet, Binarizer) {
        let wide = if view.far { self.far() } else { self.wide() };
        let mut sheet = match (view.bars, view.reach) {
            (Some(radius), _) => self.upright(view.far).clone().averaged_along_bars(radius),
            (None, WIDE) => wide.clone(),
            (None, WIDEST) => self.widest().clone(),
            (None, reach) => wide.closer(reach),
        };
        if view.size != (1.0, 1.0) {
            sheet = sheet.resized(view.size.0, view.size.1);
        }
        if view.turn != 0.0 {
            sheet = sheet.turned(view.turn);
        }
        sheet = match view.clean {
            Clean::No => sheet,
            Even(radius) => sheet.evened(radius),
            Sharpen(radius, strength) => sheet.sharpened(radius, strength),
        };
        let limit = if view.single_limit { Binarizer::GlobalHistogram } else { Binarizer::LocalAverage };
        (sheet, limit)
    }
}
