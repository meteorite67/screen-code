//! Weighing up what the different views read.
//!
//! A blurry barcode can be misread as another valid number, and copying a wrong
//! number is worse than copying nothing. QR and other 2D codes carry enough
//! spare information to prove a reading right, but barcodes made of bars mostly
//! do not, so for those several views have to agree.

use super::{Code, Point};

/// Votes needed, and how many times more than the next best, to stop looking.
const CLEAR: (u32, u32) = (5, 3);
/// The same once every view has been tried.
const ENOUGH: (u32, u32) = (3, 2);

pub struct Tally {
    click: Point,
    /// The best reading that needs no second opinion.
    certain: Option<Code>,
    /// As above, but from Apple's reader. Only used if ours finds nothing, so
    /// that a code gives the same text on a Mac and on Windows.
    spare: Option<Code>,
    votes: Vec<(Code, u32)>,
}

impl Tally {
    pub fn new(click: Point) -> Self {
        Self { click, certain: None, spare: None, votes: Vec::new() }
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
            Some((_, votes)) => *votes += weight,
            None => self.votes.push((code, weight)),
        }
    }

    /// Whether looking further could not change the answer.
    pub fn is_settled(&self) -> bool {
        self.certain.as_ref().is_some_and(|code| code.distance(self.click) == 0.0)
            || self.winner(CLEAR).is_some()
    }

    pub fn answer(&self) -> Option<Code> {
        let bars = self.winner(ENOUGH);
        let certain = self.certain.as_ref().or(self.spare.as_ref());
        match (certain, bars) {
            // A label can hold both; take the one that was clicked.
            (Some(a), Some(b)) if b.distance(self.click) < a.distance(self.click) => Some(b.clone()),
            (certain, bars) => certain.or(bars).cloned(),
        }
    }

    fn winner(&self, (least, times): (u32, u32)) -> Option<&Code> {
        let (code, votes) = self.votes.iter().max_by_key(|(_, votes)| *votes)?;
        let next = self.votes.iter().filter(|(c, _)| c.text != code.text).map(|(_, v)| *v).max();
        (*votes >= least && *votes >= times * next.unwrap_or(0)).then_some(code)
    }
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
