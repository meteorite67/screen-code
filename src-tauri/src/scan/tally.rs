//! Weighing up what the different views read.
//!
//! A blurry barcode can be misread as another valid number, and copying a wrong
//! number is worse than copying nothing. QR and other 2D codes carry enough
//! spare information to prove a reading right, but barcodes made of bars mostly
//! do not, so for those several views have to agree.

use super::printed::{fits, Part, Printed};
use super::{Code, Point, Source};

/// Votes needed, and how many times more than the next best, to stop looking.
const CLEAR: (u32, u32) = (5, 3);
/// The same once every view has been tried.
const ENOUGH: (u32, u32) = (3, 2);
/// What it is worth when most of the printed number says the same as the bars.
const PART: u32 = 2;

pub struct Tally {
    click: Point,
    /// The best reading that needs no second opinion.
    certain: Option<Code>,
    /// As above, but from Apple's reader. Only used if ours finds nothing, so
    /// that a code gives the same text on a Mac and on Windows.
    spare: Option<Code>,
    votes: Vec<(Code, u32)>,
    /// Printed digits that are not a complete number.
    parts: Vec<Part>,
    /// Printed text that nothing proves right.
    texts: Vec<Code>,
}

impl Tally {
    pub fn new(click: Point) -> Self {
        Self { click, certain: None, spare: None, votes: Vec::new(), parts: Vec::new(), texts: Vec::new() }
    }

    /// Adds what one view read. Only codes at the click count.
    pub fn add(&mut self, codes: Vec<Code>) {
        let (certain, bars) = self.split(codes);
        nearer(&mut self.certain, certain, self.click);
        self.vote(bars, 1);
    }

    /// Adds what Apple's reader found. On the test photos it was never wrong,
    /// so its word is enough for a barcode unless our own views disagree.
    #[cfg(target_os = "macos")]
    pub fn add_trusted(&mut self, codes: Vec<Code>) {
        let (certain, bars) = self.split(codes);
        nearer(&mut self.spare, certain, self.click);
        self.vote(bars, ENOUGH.0);
    }

    /// Adds what the text by the barcode says. A complete number has proved
    /// itself with its check digit, so it is enough if the bars say nothing.
    pub fn add_printed(&mut self, printed: Printed) {
        for code in printed.whole {
            self.vote(Some(code), ENOUGH.0);
        }
        self.parts.extend(printed.parts);
        self.texts.extend(printed.texts);
    }

    /// The nearest code of each kind that is close enough to be the one meant.
    fn split(&self, codes: Vec<Code>) -> (Option<Code>, Option<Code>) {
        let (mut certain, mut bars) = (None, None);
        for code in codes.into_iter().filter(|code| code.is_hit(self.click)) {
            let place = if code.proves_itself() { &mut certain } else { &mut bars };
            nearer(place, Some(code), self.click);
        }
        (certain, bars)
    }

    fn vote(&mut self, code: Option<Code>, weight: u32) {
        let Some(code) = code else { return };
        match self.votes.iter_mut().find(|(other, _)| other.text == code.text) {
            Some((other, votes)) => {
                *votes += weight;
                // The bars themselves are the better source to name.
                if other.source != Source::Code {
                    *other = code;
                }
            }
            None => self.votes.push((code, weight)),
        }
    }

    /// Whether looking further could not change the answer.
    pub fn is_settled(&self) -> bool {
        self.certain.as_ref().is_some_and(|code| code.distance(self.click) == 0.0)
            || self.winner(CLEAR).is_some()
    }

    /// Whether there is an answer from a code itself, not just from text.
    pub fn has_code(&self) -> bool {
        self.answer().is_some_and(|code| code.source == Source::Code)
    }

    pub fn answer(&self) -> Option<Code> {
        let bars = self.winner(ENOUGH);
        let certain = self.certain.as_ref().or(self.spare.as_ref());
        match (certain, bars) {
            // A label can hold both; take the one that was clicked.
            (Some(a), Some(b)) if b.distance(self.click) < a.distance(self.click) => Some(b.clone()),
            (certain, bars) => certain.or(bars).or(self.agreed_text()).cloned(),
        }
    }

    /// The printed text, if it was seen more than once and always the same.
    fn agreed_text(&self) -> Option<&Code> {
        let (first, others) = self.texts.split_first()?;
        let agreed = !others.is_empty() && others.iter().all(|other| same_text(&other.text, &first.text));
        agreed.then_some(first)
    }

    fn winner(&self, (least, times): (u32, u32)) -> Option<&Code> {
        let votes = |(code, votes): &(Code, u32)| {
            let confirmed = self.parts.iter().any(|part| fits(&code.text, &part.digits))
                || self.texts.iter().any(|text| same_text(&code.text, &text.text));
            votes + if confirmed { PART } else { 0 }
        };
        let best = self.votes.iter().max_by_key(|entry| votes(entry))?;
        let next = self.votes.iter().filter(|other| other.0.text != best.0.text).map(votes).max();
        (votes(best) >= least && votes(best) >= times * next.unwrap_or(0)).then_some(&best.0)
    }
}

/// Spaces are often printed only to make a number easier to read.
fn same_text(a: &str, b: &str) -> bool {
    a.chars().filter(|c| *c != ' ').eq(b.chars().filter(|c| *c != ' '))
}

fn nearer(place: &mut Option<Code>, code: Option<Code>, click: Point) {
    let Some(code) = code else { return };
    if place.as_ref().is_none_or(|old| code.distance(click) < old.distance(click)) {
        *place = Some(code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLICK: Point = Point { x: 50.0, y: 50.0 };

    fn code(format: &str, text: &str, left: f32) -> Code {
        let p = |x, y| Point { x, y };
        Code {
            text: text.into(),
            format: format.into(),
            corners: [p(left, 0.0), p(left + 100.0, 0.0), p(left + 100.0, 100.0), p(left, 100.0)],
            source: Source::Code,
        }
    }

    #[test]
    fn one_look_is_enough_for_a_qr_code_but_not_for_a_barcode() {
        let mut tally = Tally::new(CLICK);
        tally.add(vec![code("EAN-13", "4006381333931", 0.0)]);
        assert_eq!(tally.answer(), None);
        tally.add(vec![code("QR Code", "hello", 0.0)]);
        assert!(tally.is_settled());
        assert_eq!(tally.answer().unwrap().text, "hello");
    }

    #[test]
    fn a_barcode_needs_a_clear_majority() {
        let mut tally = Tally::new(CLICK);
        for text in ["right", "right", "wrong", "right"] {
            tally.add(vec![code("EAN-13", text, 0.0)]);
        }
        assert_eq!(tally.answer().unwrap().text, "right");
        tally.add(vec![code("EAN-13", "wrong", 0.0)]);
        assert_eq!(tally.answer(), None, "3 against 2 is too close to call");
    }

    #[test]
    fn the_clicked_code_beats_its_neighbour() {
        let mut tally = Tally::new(CLICK);
        for _ in 0..3 {
            tally.add(vec![code("EAN-13", "clicked", 0.0), code("QR Code", "beside", 60.0)]);
        }
        assert_eq!(tally.answer().unwrap().text, "clicked");
    }
}
