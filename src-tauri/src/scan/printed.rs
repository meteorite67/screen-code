//! The number printed under a barcode, for when the bars cannot be read.
//!
//! Product numbers end in a check digit worked out from the others, so a
//! misread digit is noticed. Text reading itself is done by the system.

use image::GrayImage;

use super::sheet::Sheet;
use super::{as_printed, Code, Point, Source};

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
    /// Other text right at the bars, as found on labels that are not products.
    pub texts: Vec<Code>,
}

impl Printed {
    pub fn add(&mut self, other: Self) {
        self.whole.extend(other.whole);
        self.parts.extend(other.parts);
        self.texts.extend(other.texts);
    }
}

pub struct Part {
    pub digits: String,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// Reads the number of the barcode at the click, using the system's reader. Looks
/// only where the number should be, at a size that suits the reader. Windows
/// finds little in a full picture, and Apple's reader finds other numbers.
pub fn read_strip(sheet: &Sheet, text: impl Fn(&GrayImage) -> Vec<Line>) -> Printed {
    let mut printed = Printed::default();
    let Some(bars) = sheet.bars() else { return printed };
    let width = bars.right - bars.left;
    let place = Place {
        left: bars.left - width * 0.25,
        right: bars.right + width * 0.25,
        // With a little of the bars, as the text may reach up into them.
        top: bars.bottom - width * 0.08,
        bottom: bars.bottom + width * 0.25,
    };
    // The digits of a product number are a thirteenth of its width tall.
    for digits in [40.0, 64.0] {
        if printed.whole.is_empty() {
            printed.add(read_place(sheet, &place, digits * 13.0 / width, &text));
        }
    }
    printed
}

/// Looks for the number in the whole picture, for when the strip did not show it.
/// `printed` is what the strip did show.
pub fn read_all(sheet: &Sheet, printed: &mut Printed, text: impl Fn(&GrayImage) -> Vec<Line>) {
    printed.add(find(sheet, &text(&sheet.gray)));
    // A digit standing on its own is easily overlooked in a full picture, but
    // not in one of just that line.
    if let (true, Some(part)) = (printed.whole.is_empty(), printed.parts.first()) {
        let (width, height) = (part.right - part.left, part.bottom - part.top);
        let place = Place {
            left: part.left - width * 0.3,
            right: part.right + width * 0.3,
            top: part.top - height * 0.6,
            bottom: part.bottom + height * 0.6,
        };
        printed.add(read_place(sheet, &place, (80.0 / height).max(1.0), &text));
    }
}

/// Part of a sheet.
struct Place {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// Looks only at one place, resized by `scale`.
fn read_place(sheet: &Sheet, place: &Place, scale: f32, text: impl Fn(&GrayImage) -> Vec<Line>) -> Printed {
    let (width, height) = (sheet.gray.width() as f32, sheet.gray.height() as f32);
    let (left, right) = (place.left.max(0.0), place.right.min(width));
    let (top, bottom) = (place.top.max(0.0), place.bottom.min(height));
    if right - left < 20.0 || bottom - top < 8.0 {
        return Printed::default();
    }
    let scale = scale.clamp(0.3, 4.0);
    let mut lines = text(&sheet.close_up(left, right, top, bottom, scale));
    for line in &mut lines {
        (line.left, line.right) = (line.left / scale + left, line.right / scale + left);
        (line.top, line.bottom) = (line.top / scale + top, line.bottom / scale + top);
    }
    find(sheet, &lines)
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
        if !anchor.choices.iter().any(|text| text.chars().filter(char::is_ascii_digit).count() >= 3) {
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
        if let Some(text) = its_bars.then(|| label_text(&row, sheet)).flatten() {
            let corners = corners(sheet, left, right, anchor);
            printed.texts.push(Code { text, format: String::new(), corners, source: Source::PrintedText });
        }
        for groups in readings(&row) {
            match classify(&groups) {
                Some(Number::Whole(format, digits)) => {
                    let (format, text) = as_printed(format.into(), digits);
                    if printed.whole.iter().all(|code| code.text != text) {
                        let corners = corners(sheet, left, right, anchor);
                        printed.whole.push(Code { text, format, corners, source: Source::PrintedNumber });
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

fn corners(sheet: &Sheet, left: f32, right: f32, line: &Line) -> [Point; 4] {
    [(left, line.top), (right, line.top), (right, line.bottom), (left, line.bottom)]
        .map(|(x, y)| sheet.on_screen(Point { x, y }))
}

/// What the text at the bars says, if it looks like their contents rather than
/// a heading such as "Asset tag". It must be complete, as nothing else would
/// show that a piece is missing.
fn label_text(row: &[&Line], sheet: &Sheet) -> Option<String> {
    let [line] = row else { return None };
    // Text at the edge of the picture may go on outside it.
    let edge = sheet.gray.width() as f32 * 0.01;
    if line.left < edge || line.right > sheet.gray.width() as f32 - edge {
        return None;
    }
    // Half a number stands under one side of the bars, a whole one in the middle.
    let bars = sheet.bars()?;
    // Blurred bars can themselves look like text, such as 11/111/1.
    let strokes = |c: char| !c.is_alphanumeric() || matches!(c, '1' | 'I' | 'i' | 'l' | 'L' | 'J');
    if line.height() > (bars.right - bars.left) * 0.2 || line.choices.first()?.chars().all(strokes) {
        return None;
    }
    let off_center = ((line.left + line.right) - (bars.left + bars.right)).abs() / 2.0;
    if off_center > (line.right - line.left) * 0.15 {
        return None;
    }
    if is_cut_by_glare(sheet, line, bars.left, bars.right) {
        return None;
    }
    // Code 39 is often printed with its start and stop signs, *LIKE-THIS*.
    let text = line.choices.first()?.trim().trim_matches('*').trim();
    // Several words are a description, and an odd letter is a misread one.
    if text.split_whitespace().count() > 2 || !text.is_ascii() {
        return None;
    }
    let digits = text.chars().filter(char::is_ascii_digit).count();
    // A product number would have been recognised, so this one has a mistake.
    let letters = text.chars().filter(char::is_ascii_alphabetic).count();
    // One letter and six digits is half a product number with a misread start.
    let half = letters == 1 && digits == 6 && text.contains(' ');
    let failed_number = half || classify(&groups(text)).is_some() || ((11..=15).contains(&digits) && letters <= 2);
    (digits >= 3 && text.len() >= 4 && !text.contains(':') && !failed_number).then(|| text.to_owned())
}

/// Whether a reflection crosses the text or ends it. What is under it is lost,
/// and what is left can look like a complete text.
fn is_cut_by_glare(sheet: &Sheet, line: &Line, left: f32, right: f32) -> bool {
    let gray = &sheet.gray;
    let beside = line.height();
    let across = (left.min(line.left) - beside).max(0.0) as u32..((right.max(line.right) + beside) as u32).min(gray.width());
    let down = line.top.max(0.0) as u32..(line.bottom as u32).min(gray.height());
    if across.is_empty() || down.is_empty() {
        return false;
    }
    // The darkest and brightest pixel of every column.
    let columns: Vec<(u8, u8)> = across
        .map(|x| down.clone().map(|y| gray.get_pixel(x, y)[0]).fold((255, 0), |(dark, bright), v| (v.min(dark), v.max(bright))))
        .collect();
    let mut paper: Vec<u8> = columns.iter().map(|column| column.1).collect();
    paper.sort_unstable();
    let paper = paper[paper.len() / 2];
    // Paper that is itself as bright as can be shows no reflections.
    let washed_out = |column: &(u8, u8)| column.0 >= 245 && paper < 240;
    let widest = columns.split(|column| !washed_out(column)).map(<[_]>::len).max().unwrap_or(0);
    widest as f32 > line.height() * 0.4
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
        .flat_map(|group| match group.chars().map(as_digit).collect() {
            Some(digits) => vec![digits],
            None => halves(group).unwrap_or_default(),
        })
        .collect()
}

/// The two halves of a product number with the bars between them taken for a
/// letter, as in 006381K333931.
fn halves(group: &str) -> Option<Vec<String>> {
    let (left, rest) = group.split_at_checked(6)?;
    let (middle, right) = rest.split_at_checked(rest.len().checked_sub(6)?)?;
    let digits = |half: &str| half.bytes().all(|b| b.is_ascii_digit());
    ((1..=2).contains(&middle.len()) && digits(left) && digits(right)).then(|| vec![left.into(), right.into()])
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
///
/// The check digit misses one mistake in ten, such as a digit that was not
/// seen. So the digits must also be grouped the way they are always printed.
fn classify(groups: &[String]) -> Option<Number> {
    let mut ways = vec![groups.to_vec()];
    // A book or magazine has 2 or 5 more digits, for its price or issue.
    if let Some((_, rest)) = groups.split_last().filter(|(last, _)| matches!(last.len(), 2 | 5)) {
        ways.push(rest.to_vec());
    }
    ways.extend((1..=3).filter_map(|bars| without_middle_bars(groups, bars)));
    let found: Vec<Number> = ways.iter().filter_map(|way| classify_all(way)).collect();
    let whole = found.iter().position(|number| matches!(number, Number::Whole(..)));
    found.into_iter().nth(whole.unwrap_or(0))
}

/// The longer bars between the halves of a number may be taken for ones, as in
/// 4 006381 11 333931. This gives the groups without them, if they are there.
fn without_middle_bars(groups: &[String], bars: usize) -> Option<Vec<String>> {
    let digits = groups.concat();
    let first = digits.len().checked_sub(12 + bars).filter(|first| *first <= 1)?;
    let (left, rest) = digits.split_at(first + 6);
    let (middle, right) = rest.split_at(bars);
    let mut end = 0;
    let fits = groups[..groups.len() - 1].iter().all(|group| {
        end += group.len();
        end == first || (first + 6..=first + 6 + bars).contains(&end)
    });
    (fits && middle.bytes().all(|digit| digit == b'1')).then(|| vec![left.to_owned(), right.to_owned()])
}

fn classify_all(groups: &[String]) -> Option<Number> {
    let digits = groups.concat();
    let mut end = 0;
    let gaps: Vec<usize> = groups[..groups.len().saturating_sub(1)]
        .iter()
        .map(|group| {
            end += group.len();
            end
        })
        .collect();
    // Gaps may be overlooked, but there is none in other places.
    let grouped = |places: &[usize]| gaps.iter().all(|gap| places.contains(gap));
    let format = match digits.len() {
        // An EAN-13 without its first digit, or a UPC-A without both ends.
        12 if gaps == [6] => return Some(Number::Part(digits)),
        10 if gaps == [5] => return Some(Number::Part(digits)),
        13 if grouped(&[1, 7]) => "EAN-13",
        // Its last digit stands apart. If not, it is an EAN-13 with one missing.
        12 if grouped(&[1, 6, 11]) && gaps.contains(&11) => "UPC-A",
        14 if grouped(&[1, 3, 8, 13]) && !gaps.is_empty() => "ITF",
        // So few digits could be anything without the gap in the middle.
        8 if gaps == [4] => "EAN-8",
        _ => return None,
    };
    if check_digit_is_right(&digits) {
        return Some(Number::Whole(format, digits));
    }
    match (format, &gaps[..]) {
        ("EAN-13", [1, 7]) => Some(Number::Part(digits[1..].to_owned())),
        ("UPC-A", [1, 6, 11]) => Some(Number::Part(digits[1..11].to_owned())),
        _ => None,
    }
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
        for text in ["4 006381 333931", "4006381333931", "4006381 333931 >", "4 OO6381 33393I", "4 006381 333931 51299"] {
            assert_eq!(number(text), Some(Number::Whole("EAN-13", "4006381333931".into())), "{text}");
        }
        assert_eq!(number("0 36000 29145 2"), Some(Number::Whole("UPC-A", "036000291452".into())));
    }

    #[test]
    fn a_wrong_digit_is_noticed() {
        assert_eq!(number("4 006381 333937"), Some(Number::Part("006381333937".into())));
        assert_eq!(number("0 36000 29145 8"), Some(Number::Part("3600029145".into())));
        assert_eq!(number("Tel. 02 66101029"), None);
        // These pass the check digit all the same, but are grouped wrongly.
        for text in ["5 30930 017491", "530930017491", "8 011 42 115887", "90203 011187590"] {
            assert_eq!(number(text), None, "{text}");
        }
    }

    #[test]
    fn a_short_product_number_needs_its_gap() {
        assert_eq!(number("4133 6212"), Some(Number::Whole("EAN-8", "41336212".into())));
        for text in ["41336212", "4133 6213", "41 336212"] {
            assert_eq!(number(text), None, "{text}");
        }
    }

    #[test]
    fn a_reflection_over_the_text_is_noticed() {
        let line = Line { choices: vec!["0044632251".into()], left: 100.0, right: 200.0, top: 40.0, bottom: 60.0 };
        // Grey paper with some ink, and a bright band from `from` to `to`.
        let sheet = |paper: u8, from: u32, to: u32| {
            Sheet::whole(&image::RgbaImage::from_fn(400, 100, |x, _| {
                let v = if (from..to).contains(&x) { 255 } else if x % 8 < 3 { 40 } else { paper };
                image::Rgba([v, v, v, 255])
            }))
        };
        assert!(is_cut_by_glare(&sheet(200, 195, 230), &line, 90.0, 300.0));
        assert!(!is_cut_by_glare(&sheet(200, 0, 0), &line, 90.0, 300.0));
        // Beyond the bars it does not matter, nor does the white of a clean label.
        assert!(!is_cut_by_glare(&sheet(200, 340, 400), &line, 90.0, 300.0));
        assert!(!is_cut_by_glare(&sheet(255, 195, 230), &line, 90.0, 300.0));
    }

    #[test]
    fn bars_taken_for_ones_are_left_out() {
        for text in ["4 00638111333931", "4 006381 11 333931", "4 0063811 1333931", "4 006381 1333931", "4 006381K333931"] {
            assert_eq!(number(text), Some(Number::Whole("EAN-13", "4006381333931".into())), "{text}");
        }
        assert_eq!(number("00638111333931"), Some(Number::Part("006381333931".into())));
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
