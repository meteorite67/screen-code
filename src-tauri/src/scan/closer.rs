//! A closer look at something that seems to be a code.
//!
//! It is cut out, straightened, and brought to the size at which its bars or
//! squares are a few pixels wide, whatever its size on the screen. That helps
//! small, large and tilted codes, and leaves out what is printed around them.

use zxingcpp::Binarizer;

use super::locate::{Kind, Place};
use super::sheet::Sheet;

pub struct Way {
    /// How many pixels wide to make the narrowest bars or squares.
    module: f32,
    /// Which part of the bars to use, from top to bottom.
    part: (f32, f32),
    clean: Clean,
    /// One dark/light limit for the whole picture instead of one per area.
    single_limit: bool,
}

/// Distances are in modules: the width of the narrowest bars or squares.
#[derive(Clone, Copy)]
enum Clean {
    No,
    Even(f32),
    Sharpen(f32, f32),
}
use Clean::{Even, Sharpen};

const PLAIN: Way = Way { module: 4.0, part: (0.0, 1.0), clean: Clean::No, single_limit: false };

/// A reflection often covers only the top or the bottom of the bars. What is
/// read in separate parts also counts for more than the same part read again.
const BARS: &[Way] = &[
    Way { clean: Even(8.0), ..PLAIN },
    Way { clean: Sharpen(1.0, 3.0), ..PLAIN },
    Way { module: 6.0, part: (0.0, 0.35), clean: Even(8.0), ..PLAIN },
    Way { module: 6.0, part: (0.65, 1.0), clean: Even(8.0), ..PLAIN },
    Way { part: (0.3, 0.7), clean: Sharpen(1.0, 3.0), ..PLAIN },
    Way { module: 6.0, clean: Sharpen(2.0, 4.0), ..PLAIN },
];

const GRID: &[Way] = &[
    PLAIN,
    Way { module: 5.0, clean: Even(6.0), single_limit: true, ..PLAIN },
    Way { module: 9.0, clean: Sharpen(1.0, 3.0), ..PLAIN },
    Way { single_limit: true, ..PLAIN },
    Way { module: 9.0, clean: Even(8.0), ..PLAIN },
    Way { module: 6.0, clean: Sharpen(0.7, 3.0), single_limit: true, ..PLAIN },
];

/// How many ways there are to look at each place.
pub const WAYS: usize = 6;

/// The place, cut out of the sheet and prepared in one of the ways.
pub fn look(sheet: &Sheet, place: &Place, way: usize) -> (Sheet, Binarizer) {
    let way = match place.kind {
        Kind::Bars => &BARS[way],
        Kind::Grid => &GRID[way],
    };
    let longest = place.frame.half.0.max(place.frame.half.1) * 2.0;
    // Enlarging more shows nothing new, and a very large picture takes long.
    let scale = (way.module / place.module).min(4.0).min(LONGEST / longest);
    // Readers need some blank space around a code to see where it ends.
    let blank = match place.kind {
        Kind::Bars => (place.module * 12.0, 0.0),
        Kind::Grid => (place.module * 4.0, place.module * 4.0),
    };
    let sheet = sheet.cut_out(&place.frame.slice(way.part).grown(blank.0, blank.1), scale);
    let sheet = match place.kind {
        // Anything along the bars is noise or a scratch.
        Kind::Bars => {
            let height = sheet.gray.height() as usize;
            sheet.averaged_along_bars(height * 2 / 5)
        }
        Kind::Grid => sheet,
    };
    let pixels = |modules: f32| ((modules * place.module * scale) as usize).max(1);
    let sheet = match way.clean {
        Clean::No => sheet,
        Even(radius) => sheet.evened(pixels(radius)),
        Sharpen(radius, strength) => sheet.sharpened(pixels(radius), strength),
    };
    let limit = if way.single_limit { Binarizer::GlobalHistogram } else { Binarizer::LocalAverage };
    (sheet, limit)
}

/// The longest side of a cut-out, in pixels.
const LONGEST: f32 = 1600.0;
