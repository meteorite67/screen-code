//! The number printed under a barcode, for when the bars cannot be read.
//!
//! Product numbers end in a check digit worked out from the others, so a
//! misread digit is noticed. Text reading itself is done by the system.

use image::GrayImage;

use super::sheet::Sheet;
use super::{as_printed, Code, Point};

/// A line of text that reads from left to right, in pixels of a sheet whose
/// bars stand upright.
pub struct Line {
    /// What it may say, most likely first.
    pub choices: Vec<String>,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Line {
    fn height(&self) -> f32 {
        self.bottom - self.top
    }

    /// Puts together the words Windows found on one line. It may see each digit
    /// as a word, or take text further along the label as the same line, so the
    /// distances decide: close words are joined, distant ones kept apart.
    #[cfg(any(windows, test))]
    pub fn from_words(words: &[Word]) -> Vec<Self> {
        let mut lines: Vec<Self> = Vec::new();
        for word in words {
            let height = word.bottom - word.top;
            if let Some(line) = lines.last_mut() {
                let gap = word.left - line.right;
                if gap < height * 1.5 {
                    let text = &mut line.choices[0];
                    if gap > height * 0.4 {
                        text.push(' ');
                    }
                    text.push_str(&word.text);
                    line.right = line.right.max(word.right);
                    line.top = line.top.min(word.top);
                    line.bottom = line.bottom.max(word.bottom);
                    continue;
                }
            }
            lines.push(Self {
                choices: vec![word.text.clone()],
                left: word.left,
                right: word.right,
                top: word.top,
                bottom: word.bottom,
            });
        }
        lines
    }
}

#[cfg(any(windows, test))]
pub struct Word {
    pub text: String,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

/// What the text near a barcode says about its number.
#[derive(Default)]
pub struct Printed {
    /// Complete numbers with a correct check digit.
    pub whole: Vec<Code>,
    /// Digits seen without those at the ends, which are printed apart from the
    /// others and easily missed. Good for confirming what the bars say.
    pub parts: Vec<Part>,
}

pub struct Part {
    pub digits: String,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// Reads the number of the barcode at the click, using the system's reader.
pub fn read(sheet: &Sheet, text: impl Fn(&GrayImage) -> Vec<Line>) -> Printed {
    let mut printed = find(sheet, &text(&sheet.gray));
    if !printed.whole.is_empty() {
        return printed;
    }
    // A digit standing on its own is easily overlooked in a full picture, but
    // not in one of just that line.
    if let Some(part) = printed.parts.first() {
        let (width, height) = (part.right - part.left, part.bottom - part.top);
        let left = (part.left - width * 0.3).max(0.0);
        let right = (part.right + width * 0.3).min(sheet.gray.width() as f32);
        let top = (part.top - height * 0.6).max(0.0);
        let bottom = (part.bottom + height * 0.6).min(sheet.gray.height() as f32);
        let scale = (80.0 / height).clamp(1.0, 3.0);
        let mut lines = text(&sheet.close_up(left, right, top, bottom, scale));
        for line in &mut lines {
            for (edge, start) in [
                (&mut line.left, left),
                (&mut line.right, left),
                (&mut line.top, top),
                (&mut line.bottom, top),
            ] {
                *edge = *edge / scale + start;
            }
        }
        let closer = find(sheet, &lines);
        printed.whole.extend(closer.whole);
        printed.parts.extend(closer.parts);
    }
    printed
}

/// Whether a number read from the bars agrees with some printed digits.
pub fn fits(number: &str, part: &str) -> bool {
    number.contains(part) && number.len() <= part.len() + 2
}

/// Finds the number belonging to the barcode at the click.
fn find(sheet: &Sheet, lines: &[Line]) -> Printed {
    let mut printed = Printed::default();
    let (click, on_bars) = (sheet.focus(), sheet.shows_bars());
    for anchor in lines {
        if !anchor.choices.iter().any(|text| digits_in(&groups(text)) >= 4) {
            continue;
        }
        let row = row_of(anchor, lines);
        let (left, right) = (row[0].left, row[row.len() - 1].right);
        // Text near anything else, such as a QR code beside a product number,
        // only counts if the text itself was clicked.
        let on_text = (left..right).contains(&click.x) && (anchor.top..anchor.bottom).contains(&click.y);
        let width = right - left;
        let beside = click.x > left - width * 0.2 && click.x < right + width * 0.2;
        let its_bars = on_bars && beside && sheet.bars_lead_to(left, right, anchor.top, anchor.bottom);
        if !on_text && !its_bars {
            continue;
        }
        for groups in readings(&row) {
            match classify(&groups) {
                Some(Number::Whole(format, digits)) => {
                    let (format, text) = as_printed(format.into(), digits);
                    if printed.whole.iter().all(|code| code.text != text) {
                        let at = |x, y| sheet.on_screen(Point { x, y });
                        let corners = [
                            at(left, anchor.top),
                            at(right, anchor.top),
                            at(right, anchor.bottom),
                            at(left, anchor.bottom),
                        ];
                        printed.whole.push(Code { text, format, corners, printed: true });
                    }
                }
                Some(Number::Part(digits)) if printed.parts.iter().all(|part| part.digits != digits) => {
                    let (top, bottom) = (anchor.top, anchor.bottom);
                    printed.parts.push(Part { digits, left, right, top, bottom });
                }
                _ => {}
            }
        }
    }
    printed
}

/// The line together with short pieces beside it, such as the first digit of
/// an EAN-13, which stands on its own to the left of the bars.
fn row_of<'a>(anchor: &'a Line, lines: &'a [Line]) -> Vec<&'a Line> {
    let height = anchor.height();
    let mut row: Vec<&Line> = lines
        .iter()
        .filter(|line| {
            let level = ((line.top + line.bottom) - (anchor.top + anchor.bottom)).abs() / 2.0;
            let gap = (line.left - anchor.right).max(anchor.left - line.right);
            let short = line.choices.iter().any(|text| (1..=7).contains(&digits_in(&groups(text))));
            std::ptr::eq(*line, anchor) || (short && level < height * 0.7 && gap < height * 2.5)
        })
        .collect();
    row.sort_by(|a, b| a.left.total_cmp(&b.left));
    row
}

/// Every combination of what the pieces of a row may say, within reason.
fn readings(row: &[&Line]) -> Vec<Vec<String>> {
    let mut all: Vec<Vec<String>> = vec![Vec::new()];
    for line in row {
        all = all
            .iter()
            .flat_map(|before| line.choices.iter().map(move |text| [before.clone(), groups(text)].concat()))
            .take(64)
            .collect();
    }
    all
}

fn digits_in(groups: &[String]) -> usize {
    groups.iter().map(String::len).sum()
}

/// Splits text into its groups of digits, allowing for letters that look like
/// digits. Groups with other letters in them are dropped.
fn groups(text: &str) -> Vec<String> {
    let digits = text.chars().filter(char::is_ascii_digit).count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    if letters > digits {
        return Vec::new();
    }
    text.split(|c: char| !c.is_alphanumeric() && c != '|')
        .filter(|group| !group.is_empty())
        .filter_map(|group| group.chars().map(as_digit).collect())
        .collect()
}

fn as_digit(c: char) -> Option<char> {
    Some(match c {
        '0'..='9' => c,
        'O' | 'o' | 'D' | 'Q' => '0',
        'I' | 'l' | 'i' | '|' => '1',
        'Z' | 'z' => '2',
        'S' | 's' => '5',
        'G' | 'b' => '6',
        'B' => '8',
        _ => return None,
    })
}

#[derive(Debug, PartialEq)]
enum Number {
    Whole(&'static str, String),
    Part(String),
}

/// Recognises a product number in a row of digit groups.
fn classify(groups: &[String]) -> Option<Number> {
    let mut part = None;
    for start in 0..groups.len() {
        for end in start + 1..=groups.len() {
            let window = &groups[start..end];
            let sizes: Vec<usize> = window.iter().map(String::len).collect();
            let digits = window.concat();
            let format = match (digits.len(), &sizes[..]) {
                // An EAN-13 without its first digit, or a UPC-A without both ends.
                (12, [6, 6]) | (10, [5, 5]) => {
                    part = Some(digits);
                    continue;
                }
                (13, _) => "EAN-13",
                (12, _) => "UPC-A",
                (14, _) => "ITF",
                _ => continue,
            };
            if check_digit_is_right(&digits) {
                return Some(Number::Whole(format, digits));
            }
        }
    }
    part.map(Number::Part)
}

/// The check used by EAN, UPC and ITF-14: from the right, digits count three
/// times and once in turn, and the total must be a multiple of ten.
fn check_digit_is_right(digits: &str) -> bool {
    let total: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, digit)| (digit - b'0') as u32 * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    total.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(text: &str) -> Option<Number> {
        classify(&groups(text))
    }

    #[test]
    fn knows_a_product_number_however_it_is_grouped() {
        for text in ["4 006381 333931", "4006381333931", "4006381 333931 >", "4 OO6381 33393I"] {
            assert_eq!(number(text), Some(Number::Whole("EAN-13", "4006381333931".into())), "{text}");
        }
        assert_eq!(number("0 36000 29145 2"), Some(Number::Whole("UPC-A", "036000291452".into())));
    }

    #[test]
    fn a_wrong_digit_is_noticed() {
        assert_eq!(number("4 006381 333937"), Some(Number::Part("006381333937".into())));
        assert_eq!(number("0 36000 29145 8"), Some(Number::Part("3600029145".into())));
        assert_eq!(number("Tel. 02 66101029"), None);
    }

    #[test]
    fn words_are_joined_by_their_distance() {
        let word = |text: &str, left: f32, right: f32| Word { text: text.into(), left, right, top: 0.0, bottom: 20.0 };
        let words = [word("40", 0.0, 28.0), word("06", 31.0, 59.0), word("381", 75.0, 117.0), word("ml", 200.0, 230.0)];
        let lines: Vec<String> = Line::from_words(&words).into_iter().map(|line| line.choices[0].clone()).collect();
        assert_eq!(lines, ["4006 381", "ml"]);
    }

    #[test]
    fn part_of_a_number_fits_only_the_right_code() {
        assert!(fits("4006381333931", "006381333931"));
        assert!(fits("036000291452", "3600029145"));
        assert!(!fits("4006381333948", "006381333931"));
    }
}
