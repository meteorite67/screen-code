//! Finding places that look like a code, without reading them.
//!
//! The bars of a barcode all run the same way, over a whole block. The squares
//! of a 2D code give just as many edges, but in two directions at right angles.
//! So the picture is divided into small blocks, at several sizes, and a frame is
//! grown around those full of edges. What is inside is then straightened and
//! checked, because lines of text, tables and photos have many edges too.

use image::{imageops, GrayImage};

use super::sheet::{between, blur};
use super::{length, Corners, Point};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A barcode.
    Bars,
    /// A QR code or another 2D code.
    Grid,
}

/// Something that looks like a code.
#[derive(Debug, Clone)]
pub struct Place {
    pub kind: Kind,
    pub frame: Frame,
    /// How much it looks like a code; see `WORTH_SHOWING`.
    pub score: f32,
    /// Roughly how wide its narrowest bars or squares are, in pixels.
    pub module: f32,
}

/// A rectangle that may be turned. For a barcode, its own x runs across the bars.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub middle: Point,
    /// The direction of its own x, in radians.
    pub angle: f32,
    /// Half its size along its own x and y.
    pub half: (f32, f32),
}

impl Frame {
    /// The point at (u, v) from the middle, along its own x and y.
    pub fn at(&self, u: f32, v: f32) -> Point {
        let (sin, cos) = self.angle.sin_cos();
        Point { x: self.middle.x + u * cos - v * sin, y: self.middle.y + u * sin + v * cos }
    }

    /// The opposite of `at`.
    pub fn within(&self, p: Point) -> (f32, f32) {
        let (sin, cos) = self.angle.sin_cos();
        let (x, y) = (p.x - self.middle.x, p.y - self.middle.y);
        (x * cos + y * sin, y * cos - x * sin)
    }

    pub fn corners(&self) -> Corners {
        let (u, v) = self.half;
        [self.at(-u, -v), self.at(u, -v), self.at(u, v), self.at(-u, v)]
    }

    pub fn area(&self) -> f32 {
        4.0 * self.half.0 * self.half.1
    }

    /// Whether this covers at least this share of the other frame.
    pub fn covers(&self, other: &Self, share: f32) -> bool {
        const STEPS: usize = 8;
        let spot = |i: usize| (i as f32 + 0.5) / STEPS as f32 * 2.0 - 1.0;
        let covered = (0..STEPS * STEPS).filter(|i| {
            self.holds(other.at(spot(i % STEPS) * other.half.0, spot(i / STEPS) * other.half.1))
        });
        covered.count() as f32 >= share * (STEPS * STEPS) as f32
    }

    pub fn holds(&self, p: Point) -> bool {
        let (u, v) = self.within(p);
        u.abs() <= self.half.0 && v.abs() <= self.half.1
    }

    /// Whether a click here may have been meant for it, as clicks can be a bit off.
    fn is_hit(&self, p: Point) -> bool {
        let (u, v) = self.within(p);
        let away = (u.abs() - self.half.0).max(0.0).hypot((v.abs() - self.half.1).max(0.0));
        away <= (self.half.0.max(self.half.1) * 0.4).max(24.0)
    }

    pub fn grown(&self, u: f32, v: f32) -> Self {
        Self { half: (self.half.0 + u, self.half.1 + v), ..*self }
    }

    /// The part between these shares of its height.
    pub fn slice(&self, (from, to): (f32, f32)) -> Self {
        let (u, v) = self.half;
        self.part((-u, u), ((from * 2.0 - 1.0) * v, (to * 2.0 - 1.0) * v))
    }

    fn scaled(&self, by: f32) -> Self {
        let middle = Point { x: self.middle.x * by, y: self.middle.y * by };
        Self { middle, half: (self.half.0 * by, self.half.1 * by), ..*self }
    }

    /// The part between these, along its own x and y.
    fn part(&self, u: (f32, f32), v: (f32, f32)) -> Self {
        let middle = self.at((u.0 + u.1) / 2.0, (v.0 + v.1) / 2.0);
        Self { middle, half: ((u.1 - u.0) / 2.0, (v.1 - v.0) / 2.0), ..*self }
    }

    /// The part between these steps, out of so many across and down.
    fn cut(&self, across: (usize, usize, usize), down: (usize, usize, usize)) -> Self {
        let ends = |(from, to, of): (usize, usize, usize), half: f32| {
            let along = |step: usize| (step as f32 / of as f32 * 2.0 - 1.0) * half;
            (along(from), along(to))
        };
        self.part(ends(across, self.half.0), ends(down, self.half.1))
    }

    /// The frame around this one and another, if they lie in line, are about
    /// equally wide and have only a small gap between them.
    fn joined_with(&self, other: &Self, kind: Kind) -> Option<Self> {
        let turn = match kind {
            Kind::Bars => std::f32::consts::PI,
            Kind::Grid => std::f32::consts::FRAC_PI_2,
        };
        let apart = (self.angle - other.angle).rem_euclid(turn);
        if apart.min(turn - apart) > 0.15 {
            return None;
        }
        let corners = other.corners().map(|p| self.within(p));
        let ends = |pick: fn(&(f32, f32)) -> f32| {
            corners.iter().map(pick).fold((f32::MAX, f32::MIN), |(low, high), v| (low.min(v), high.max(v)))
        };
        let (u, v) = (ends(|p| p.0), ends(|p| p.1));
        let both = |(low, high): (f32, f32), half: f32| (low.min(-half), high.max(half));
        // Compared with the length they take up together: what they share, which
        // is negative if there is a gap.
        let shared = |ends: (f32, f32), half: f32| {
            let all = both(ends, half);
            (ends.1.min(half) - ends.0.max(-half)) / (all.1 - all.0)
        };
        let (across, down) = (shared(u, self.half.0), shared(v, self.half.1));
        let in_line = |along: f32, next: f32| along > 0.7 && (-0.3..0.1).contains(&next);
        (in_line(across, down) || in_line(down, across)).then(|| self.part(both(u, self.half.0), both(v, self.half.1)))
    }
}

/// Side of a block, in pixels.
const CELL: usize = 8;

/// Slighter changes in brightness than this are noise, or shading.
const FAINT: f32 = 3.0;

/// What the edges in a block, or in several, add up to.
#[derive(Debug, Clone, Copy, Default)]
struct Edges {
    /// Their strengths squared, and the squares of those.
    energy: f32,
    squared: f32,
    /// Their directions, doubled so that the two sides of a bar add up.
    double: (f32, f32),
    /// The same four times over, so that edges at right angles add up too.
    fourfold: (f32, f32),
}

impl Edges {
    /// How the brightness changes across and down at one spot.
    fn new(across: f32, down: f32) -> Self {
        let energy = across * across + down * down;
        if energy < FAINT * FAINT {
            return Self::default();
        }
        let double = (across * across - down * down, 2.0 * across * down);
        let fourfold = ((double.0 * double.0 - double.1 * double.1) / energy, 2.0 * double.0 * double.1 / energy);
        Self { energy, squared: energy * energy, double, fourfold }
    }

    fn add(&mut self, other: &Self) {
        self.energy += other.energy;
        self.squared += other.squared;
        self.double.0 += other.double.0;
        self.double.1 += other.double.1;
        self.fourfold.0 += other.fourfold.0;
        self.fourfold.1 += other.fourfold.1;
    }

    /// From 0 to 1: how far they all run the same way.
    fn one_way(&self) -> f32 {
        self.double.0.hypot(self.double.1) / (self.energy + 1.0)
    }

    /// From 0 to 1: how far they run in two directions at right angles.
    fn two_way(&self) -> f32 {
        self.fourfold.0.hypot(self.fourfold.1) / (self.energy + 1.0)
    }

    /// From 0 to 1: how much of the area has edges. A code is full of them, while
    /// a single line has all its strength in one place.
    fn spread(&self, pixels: f32) -> f32 {
        self.energy * self.energy / (pixels * self.squared + 1.0)
    }

    fn strength(&self, pixels: f32) -> f32 {
        (self.energy / pixels).sqrt()
    }

    fn direction(&self, kind: Kind) -> f32 {
        match kind {
            Kind::Bars => self.double.1.atan2(self.double.0) / 2.0,
            Kind::Grid => self.fourfold.1.atan2(self.fourfold.0) / 4.0,
        }
    }
}

/// The edges of a picture, block by block.
struct Map {
    width: usize,
    height: usize,
    cells: Vec<Edges>,
}

impl Map {
    fn new(gray: &GrayImage) -> Self {
        let (columns, rows) = (gray.width() as usize, gray.height() as usize);
        let (width, height) = (columns / CELL, rows / CELL);
        let mut cells = vec![Edges::default(); width * height];
        let row = |y: usize| &gray.as_raw()[y * columns..][..columns];
        for y in 1..(height * CELL).min(rows.saturating_sub(1)) {
            let (above, here, below) = (row(y - 1), row(y), row(y + 1));
            let line = &mut cells[y / CELL * width..][..width];
            for x in 1..(width * CELL).min(columns - 1) {
                let column = |x: usize| above[x] as i32 + 2 * here[x] as i32 + below[x] as i32;
                let level = |row: &[u8]| row[x - 1] as i32 + 2 * row[x] as i32 + row[x + 1] as i32;
                let (across, down) = (column(x + 1) - column(x - 1), level(below) - level(above));
                line[x / CELL].add(&Edges::new(across as f32 / 4.0, down as f32 / 4.0));
            }
        }
        Self { width, height, cells }
    }

    fn cell_at(&self, p: Point) -> Option<&Edges> {
        let (x, y) = (p.x / CELL as f32, p.y / CELL as f32);
        let inside = x >= 0.0 && y >= 0.0 && x < self.width as f32 && y < self.height as f32;
        inside.then(|| &self.cells[y as usize * self.width + x as usize])
    }

    fn middle_of(&self, cell: usize) -> Point {
        let middle = |i: usize| (i as f32 + 0.5) * CELL as f32;
        Point { x: middle(cell % self.width), y: middle(cell / self.width) }
    }

    /// The blocks whose middle is inside the frame.
    fn inside<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = usize> + 'a {
        let corners = frame.corners();
        let range = |pick: fn(&Point) -> f32, count: usize| {
            let ends = corners.iter().map(pick).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
            let cell = |v: f32| (v / CELL as f32).max(0.0) as usize;
            cell(ends.0)..(cell(ends.1) + 1).min(count)
        };
        let columns = range(|p| p.x, self.width);
        range(|p| p.y, self.height).flat_map(move |y| columns.clone().map(move |x| y * self.width + x)).filter(|&cell| frame.holds(self.middle_of(cell)))
    }

    /// The sum over the blocks at most `reach` away from each block.
    fn summed(&self, reach: usize) -> Vec<Edges> {
        let near = |i: usize, count: usize| i.saturating_sub(reach)..(i + reach + 1).min(count);
        (0..self.cells.len())
            .map(|cell| {
                let mut sum = Edges::default();
                for y in near(cell / self.width, self.height) {
                    for x in near(cell % self.width, self.width) {
                        sum.add(&self.cells[y * self.width + x]);
                    }
                }
                sum
            })
            .collect()
    }

    /// The usual strength of the edges on a line between two points of the frame,
    /// counting only those that belong to this kind of code.
    fn along_line(&self, frame: &Frame, kind: Kind, from: (f32, f32), to: (f32, f32)) -> f32 {
        let steps = ((to.0 - from.0).hypot(to.1 - from.1) / CELL as f32).round().max(1.0);
        let (sin, cos) = (2.0 * frame.angle).sin_cos();
        let strength = |step: usize| {
            let part = (step as f32 + 0.5) / steps;
            let p = frame.at(from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
            let cell = self.cell_at(p)?;
            Some(match kind {
                Kind::Bars => (cell.double.0 * cos + cell.double.1 * sin).max(0.0).sqrt(),
                Kind::Grid => cell.energy.sqrt(),
            })
        };
        (0..steps as usize).filter_map(strength).sum::<f32>() / steps
    }
}

/// The picture at full size, half that, and so on, with how many times smaller
/// each is. In one of them the bars or squares are a few pixels wide.
fn sizes(gray: &GrayImage) -> Vec<(GrayImage, f32)> {
    let mut all = vec![(gray.clone(), 1.0)];
    while all.len() < 4 {
        let (last, scale) = &all[all.len() - 1];
        let (width, height) = (last.width() / 2, last.height() / 2);
        if width.min(height) < 64 {
            break;
        }
        all.push((imageops::resize(last, width, height, imageops::FilterType::Triangle), scale * 2.0));
    }
    all
}

/// Asked now and then whether the places are still wanted.
pub type GoOn<'a> = dyn Fn() -> bool + Sync + 'a;

/// Everything in the picture that looks like a code.
pub fn everywhere(gray: &GrayImage, go_on: &GoOn) -> Vec<Place> {
    best_of(at_all_sizes(gray, None, go_on), WORTH_SHOWING)
}

/// What a click may have been meant for, the likeliest first. It takes less to
/// look like a code there, as the user says that it is one.
pub fn near(gray: &GrayImage, click: Point) -> Vec<Place> {
    let mut places = best_of(at_all_sizes(gray, Some(click), &|| true), WORTH_A_LOOK);
    places.retain(|place| place.frame.is_hit(click));
    places
}

fn at_all_sizes(gray: &GrayImage, click: Option<Point>, go_on: &GoOn) -> Vec<Place> {
    let sizes = sizes(gray);
    std::thread::scope(|threads| {
        let found: Vec<_> = sizes.iter().map(|(gray, scale)| {
            let whole = &sizes[0].0;
            threads.spawn(move || at_size(whole, gray, *scale, click, go_on))
        }).collect();
        found.into_iter().flat_map(|found| found.join().unwrap_or_default()).collect()
    })
}

/// The score of a place that is pointed out to the user.
const WORTH_SHOWING: f32 = 2.5;
/// The score of a place that is looked at when it is clicked.
const WORTH_A_LOOK: f32 = -4.0;

/// One place for each code, as most are found at several sizes.
fn best_of(mut places: Vec<Place>, least: f32) -> Vec<Place> {
    places.retain(|place| place.score >= least);
    places.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut best: Vec<Place> = Vec::new();
    for place in places {
        let same = |other: &Place| other.frame.covers(&place.frame, 0.4) || place.frame.covers(&other.frame, 0.4);
        match best.iter().position(same) {
            None => best.push(place),
            // Part of a code can look as good as all of it.
            Some(i) => {
                let old = &best[i];
                let larger = (1.2..4.0).contains(&(place.frame.area() / old.frame.area()));
                if larger && place.frame.covers(&old.frame, 0.9) && place.kind == old.kind && place.score > old.score - 0.7 {
                    best[i] = place;
                }
            }
        }
    }
    best
}

fn at_size(whole: &GrayImage, gray: &GrayImage, scale: f32, click: Option<Point>, go_on: &GoOn) -> Vec<Place> {
    let click = click.map(|p| Point { x: p.x / scale, y: p.y / scale });
    let map = Map::new(gray);
    let mut places = Vec::new();
    for kind in [Kind::Bars, Kind::Grid] {
        let mut frames = frames(&map, kind, click);
        frames.extend(joined(&frames, kind));
        let check = match kind {
            Kind::Bars => check_bars,
            Kind::Grid => check_grid,
        };
        places.extend(frames.into_iter().take_while(|_| go_on()).filter_map(|frame| check(gray, frame)).map(|place| {
            let frame = place.frame.scaled(scale);
            let more = crossings(whole, &frame) / crossings(gray, &place.frame).max(1.0);
            let score = place.score - 6.0 * (more - 1.4).clamp(0.0, 2.0);
            Place { frame, module: place.module * scale, score, ..place }
        }));
    }
    places
}

/// Frames grown from the likeliest blocks.
fn frames(map: &Map, kind: Kind, click: Option<Point>) -> Vec<Frame> {
    let reach = match kind {
        Kind::Bars => 1,
        Kind::Grid => 2,
    };
    let near = map.summed(reach);
    let pixels = ((2 * reach + 1) * CELL).pow(2) as f32;
    let mut starts: Vec<(f32, usize)> = near
        .iter()
        .map(|edges| {
            let fits = match kind {
                Kind::Bars => edges.one_way() > 0.7,
                Kind::Grid => edges.one_way() < 0.75,
            };
            if fits && edges.strength(pixels) > 4.0 { edges.spread(pixels) } else { 0.0 }
        })
        .enumerate()
        .filter(|(cell, likely)| *likely > 0.08 && click.is_none_or(|click| length(map.middle_of(*cell), click) < NEARBY))
        .map(|(cell, likely)| (likely, cell))
        .collect();
    starts.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut taken = vec![false; map.cells.len()];
    let mut frames: Vec<Frame> = Vec::new();
    for (_, start) in starts {
        if std::mem::replace(&mut taken[start], true) {
            continue;
        }
        let mut frame = grow(map, kind, map.middle_of(start), near[start].direction(kind));
        // Once more, now that the direction is known from all of it.
        if large_enough(&frame, kind) {
            let mut all = Edges::default();
            for cell in map.inside(&frame) {
                all.add(&map.cells[cell]);
                taken[cell] = true;
            }
            frame = grow(map, kind, frame.middle, all.direction(kind));
        }
        map.inside(&frame).for_each(|cell| taken[cell] = true);
        let known = frames.iter().any(|other| other.covers(&frame, 0.9) && frame.covers(other, 0.9));
        if !known && large_enough(&frame, kind) {
            frames.push(frame);
        }
    }
    frames
}

/// How far from the click a frame may start to grow, in pixels.
const NEARBY: f32 = 12.0 * CELL as f32;

/// Whether a frame is worth checking. Smaller codes stand out at a larger size.
fn large_enough(frame: &Frame, kind: Kind) -> bool {
    let (across, down) = (frame.half.0 * 2.0, frame.half.1 * 2.0);
    match kind {
        Kind::Bars => across >= 56.0 && down >= 8.0,
        Kind::Grid => across.min(down) >= 16.0 && across.max(down) >= 24.0,
    }
}

/// Starts with a small frame and moves its sides outwards for as long as there
/// is more of the same just outside.
fn grow(map: &Map, kind: Kind, middle: Point, angle: f32) -> Frame {
    let step = CELL as f32;
    let mut frame = Frame { middle, angle, half: (step * 1.5, step * 1.5) };
    let (mut sum, mut lines) = (0.0, 0.0);
    for row in [-1.0, 0.0, 1.0] {
        sum += map.along_line(&frame, kind, (-1.5 * step, row * step), (1.5 * step, row * step)) * 3.0;
        lines += 3.0;
    }
    let mut open = [true; 4];
    while open.contains(&true) {
        for (side, open) in open.iter_mut().enumerate().filter(|(_, open)| **open) {
            let (u, v) = frame.half;
            let beside = |away: f32| match side {
                0 => map.along_line(&frame, kind, (u + away, -v), (u + away, v)),
                1 => map.along_line(&frame, kind, (-u - away, -v), (-u - away, v)),
                2 => map.along_line(&frame, kind, (-u, v + away), (u, v + away)),
                _ => map.along_line(&frame, kind, (-u, -v - away), (u, -v - away)),
            };
            let enough = sum / lines * 0.4;
            let mut by = step;
            let mut found = beside(step * 0.5);
            // A wide bar or space can leave a block without edges.
            if found < enough && kind == Kind::Bars && side < 2 {
                found = beside(step * 1.5);
                by = step * 2.0;
            }
            if found < enough {
                *open = false;
                continue;
            }
            let length = if side < 2 { v } else { u } * 2.0 / step;
            sum += found * length;
            lines += length;
            frame = match side {
                0 => frame.part((-u, u + by), (-v, v)),
                1 => frame.part((-u - by, u), (-v, v)),
                2 => frame.part((-u, u), (-v, v + by)),
                _ => frame.part((-u, u), (-v - by, v)),
            };
        }
    }
    frame
}

/// Pairs of frames that may be one code with a line of glare through it.
fn joined(frames: &[Frame], kind: Kind) -> Vec<Frame> {
    let pairs = frames.iter().enumerate().flat_map(|(i, a)| frames[i + 1..].iter().filter_map(|b| a.joined_with(b, kind)));
    pairs.take(MOST_PAIRS).collect()
}

/// A page of text gives many pairs, none of which are a code.
const MOST_PAIRS: usize = 100;

/// A small, straightened picture of a frame.
struct Patch {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

/// Shown where a frame reaches past the picture. No bars or squares there.
const OUTSIDE: f32 = 128.0;

impl Patch {
    fn new(gray: &GrayImage, frame: &Frame, width: usize, height: usize) -> Self {
        let (columns, rows) = (gray.width() as usize, gray.height() as usize);
        let along = |step: usize, of: usize| (step as f32 + 0.5) / of as f32 * 2.0 - 1.0;
        let mut values = Vec::with_capacity(width * height);
        for row in 0..height {
            for column in 0..width {
                let p = frame.at(along(column, width) * frame.half.0, along(row, height) * frame.half.1);
                let (x, y) = (p.x - 0.5, p.y - 0.5);
                let inside = x >= 0.0 && y >= 0.0 && x < columns as f32 - 1.0 && y < rows as f32 - 1.0;
                values.push(if inside { between(gray.as_raw(), columns, x, y) as f32 } else { OUTSIDE });
            }
        }
        Self { width, height, values }
    }

    fn row(&self, y: usize) -> &[f32] {
        &self.values[y * self.width..][..self.width]
    }

    /// Evens out light and shade; 0 is the usual brightness nearby.
    fn evened(mut self) -> Self {
        let radius = (self.width.max(self.height) / 10).max(6);
        let squares: Vec<f32> = self.values.iter().map(|v| v * v).collect();
        let mean = blur(&self.values, self.width, self.height, radius);
        let mean_square = blur(&squares, self.width, self.height, radius);
        let spreads: Vec<f32> = mean.iter().zip(&mean_square).map(|(m, s)| (s - m * m).max(0.0).sqrt()).collect();
        // Plain paper must stay plain.
        let least = share_below(&spreads, 0.7) * 0.25 + 1.0;
        for ((v, m), spread) in self.values.iter_mut().zip(&mean).zip(&spreads) {
            *v = 50.0 * (*v - m) / (spread + least);
        }
        self
    }
}

/// How many light and dark parts a line across the frame meets.
fn crossings(gray: &GrayImage, frame: &Frame) -> f32 {
    let patch = Patch::new(gray, frame, (frame.half.0 * 2.0) as usize, 7);
    let turns: Vec<f32> = (0..patch.height).map(|y| turning_points(patch.row(y), contrast(patch.row(y)) * 0.25) as f32).collect();
    share_below(&turns, 0.5)
}

fn check_bars(gray: &GrayImage, frame: Frame) -> Option<Place> {
    let looked = frame.grown(frame.half.0 * 0.15 + 8.0, frame.half.1 * 0.2 + 8.0);
    let width = ((looked.half.0 * 2.0) as usize).min(512);
    let height = ((looked.half.1 * 2.0) as usize).min(40);
    let patch = Patch::new(gray, &looked, width, height);
    let rows: Vec<Vec<f32>> = (0..height).map(|y| without_shade(patch.row(y), width / 8)).collect();
    let turns = |values: &[f32]| turning_points(values, contrast(values) * 0.15);
    // A quick first look, at a few rows that would cross the bars.
    if [height / 3, height / 2, height * 2 / 3].iter().all(|&y| turns(&rows[y]) < FEWEST_TURNS) {
        return None;
    }

    // Rows across the same bars are alike. Find the most typical row and those
    // like it, though glare may have spoiled some in between.
    let alike: Vec<Vec<f32>> = rows.iter().map(|a| rows.iter().map(|b| likeness(a, b)).collect()).collect();
    let typical: Vec<f32> = alike.iter().map(|row| share_below(row, 0.5)).collect();
    let best = (0..height).max_by(|&a, &b| typical[a].total_cmp(&typical[b]))?;
    let group: Vec<usize> = (0..height).filter(|&y| alike[best][y] > 0.6).collect();
    let (top, bottom) = (*group.first()?, *group.last()? + 1);
    let mut mean = vec![0.0; width];
    for &y in &group {
        mean.iter_mut().zip(&rows[y]).for_each(|(sum, v)| *sum += v / group.len() as f32);
    }

    // Where the bars begin and end.
    let change: Vec<f32> = (0..width).map(|x| (mean[(x + 1).min(width - 1)] - mean[x.saturating_sub(1)]).abs()).collect();
    let enough = share_below(&change, 0.9) * 0.3;
    let (left, right) = longest_run((0..width).filter(|&x| change[x] > enough), width / 8)?;
    let inside = &mean[left..right];
    let turns = turns(inside);
    if turns < FEWEST_TURNS {
        return None;
    }
    let frame = looked.cut((left, right, width), (top, bottom, height));
    let share = group.len() as f32 / (bottom - top) as f32;
    let same = group.iter().map(|&y| alike[best][y]).sum::<f32>() / group.len() as f32;
    let regular = regularity(inside);
    if regular > 0.7 {
        return None;
    }
    let contrast = contrast(inside);
    let score = 4.1 * (turns as f32).log2().min(5.5) + 7.7 * same + 5.0 * share - 7.5 * regular
        + 7.0 * (contrast / 80.0).min(1.0) - 1.95 * (frame.half.0 / frame.half.1).log2().clamp(0.0, 5.0) - 32.3;
    // A bar or space is 1.7 modules wide on average.
    let module = frame.half.0 * 2.0 / (turns as f32 * 1.7);
    Some(Place { kind: Kind::Bars, frame, score, module })
}

/// The shortest barcodes have 43 bars and spaces, but blur joins some.
const FEWEST_TURNS: usize = 12;

fn check_grid(gray: &GrayImage, frame: Frame) -> Option<Place> {
    let looked = frame.grown(frame.half.0 * 0.1 + 8.0, frame.half.1 * 0.1 + 8.0);
    let step = (looked.half.0.max(looked.half.1) * 2.0 / 256.0).max(1.0);
    let (width, height) = ((looked.half.0 * 2.0 / step) as usize, (looked.half.1 * 2.0 / step) as usize);
    let patch = Patch::new(gray, &looked, width, height).evened();
    let (mut across, mut down) = (vec![0f32; width], vec![0f32; height]);
    let mut total = Edges::default();
    for (y, down) in down.iter_mut().enumerate().take(height - 1).skip(1) {
        let (above, here, below) = (patch.row(y - 1), patch.row(y), patch.row(y + 1));
        for x in 1..width - 1 {
            let edge = Edges::new(here[x + 1] - here[x - 1], below[x] - above[x]);
            across[x] += edge.energy.sqrt();
            *down += edge.energy.sqrt();
            total.add(&edge);
        }
    }
    let (left, right, least_across) = busy_part(&across)?;
    let (top, bottom, least_down) = busy_part(&down)?;
    let (w, h) = (right - left, bottom - top);
    if w.min(h) < 12 {
        return None;
    }

    let values: Vec<f32> = (top..bottom).flat_map(|y| &patch.row(y)[left..right]).copied().collect();
    let columns: Vec<Vec<f32>> = (0..w).map(|x| values.iter().skip(x).step_by(w).copied().collect()).collect();
    let range = share_below(&values, 0.95) - share_below(&values, 0.05);
    let turns = |line: &[f32]| turning_points(line, range * 0.15) as f32;
    let row_turns = share_below(&values.chunks(w).map(turns).collect::<Vec<_>>(), 0.5);
    let column_turns = share_below(&columns.iter().map(|column| turns(column)).collect::<Vec<_>>(), 0.5);
    let average = |line: &[f32]| line.iter().sum::<f32>() / line.len() as f32;
    let row_means: Vec<f32> = values.chunks(w).map(average).collect();
    let column_means: Vec<f32> = columns.iter().map(|column| average(column)).collect();
    let dark = values.iter().filter(|v| **v < 0.0).count() as f32 / values.len() as f32;
    let frame = looked.cut((left, right, width), (top, bottom, height));
    let waves = (deviation(&row_means) / range, deviation(&column_means) / range);
    let aspect = (frame.half.0 / frame.half.1).log2().abs();
    let spread = total.spread((width * height) as f32);
    let score = 1.16 * row_turns.min(column_turns).max(1.0).log2().min(4.5) - 3.0 * aspect + 5.7 * total.two_way().min(0.6)
        + 2.7 * least_across.min(least_down).min(1.0) - 29.0 * (dark - 0.47).abs() - 21.0 * waves.0.max(waves.1) + 17.3 * spread.min(0.3) - 5.4;
    // Of two squares next to each other, half have the same colour.
    let module = frame.half.0.min(frame.half.1) / row_turns.min(column_turns).max(1.0);
    Some(Place { kind: Kind::Grid, frame, score, module })
}

/// Where a code begins and ends, given the strength of the edges at each step
/// across it. Also how strong the weakest part in between is, next to the usual:
/// a code has edges everywhere, while there are blanks between lines of text.
fn busy_part(edges: &[f32]) -> Option<(usize, usize, f32)> {
    let reach = (edges.len() / 32).max(1);
    let near = |i: usize| &edges[i.saturating_sub(reach)..(i + reach + 1).min(edges.len())];
    let smooth: Vec<f32> = (0..edges.len()).map(|i| near(i).iter().sum::<f32>() / near(i).len() as f32).collect();
    let typical = share_below(&smooth, 0.7).max(0.001);
    let (from, to) = longest_run((0..smooth.len()).filter(|&i| smooth[i] > typical * 0.35), edges.len() / 12 + 1)?;
    let edge = (to - from) / 10;
    let least = smooth[from + edge..to - edge].iter().copied().fold(f32::MAX, f32::min);
    Some((from, to, least / typical))
}

/// The value that this share of all values is below.
fn share_below(values: &[f32], share: f32) -> f32 {
    let mut values = values.to_vec();
    let place = ((values.len() - 1) as f32 * share) as usize;
    *values.select_nth_unstable_by(place, f32::total_cmp).1
}

/// How far light and dark are apart, leaving out the extremes.
fn contrast(values: &[f32]) -> f32 {
    share_below(values, 0.9) - share_below(values, 0.1)
}

fn deviation(values: &[f32]) -> f32 {
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    (values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32).sqrt()
}

/// The longest stretch without a gap wider than `gap`.
fn longest_run(places: impl Iterator<Item = usize>, gap: usize) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    let mut now: Option<(usize, usize)> = None;
    for place in places {
        let from = now.filter(|(_, to)| place - to < gap).map_or(place, |(from, _)| from);
        now = Some((from, place + 1));
        if best.is_none_or(|(a, b)| place + 1 - from > b - a) {
            best = now;
        }
    }
    best
}

/// How often the values turn from rising to falling or back, not counting ripples.
fn turning_points(values: &[f32], ripple: f32) -> usize {
    let (mut turns, mut edge, mut rising) = (0, values[0], true);
    for &v in values {
        let ahead = if rising { v - edge } else { edge - v };
        if ahead > 0.0 {
            edge = v;
        } else if ahead < -ripple {
            (edge, rising) = (v, !rising);
            turns += 1;
        }
    }
    turns
}

/// How well the values match themselves moved along, which they do when they
/// repeat at an even distance: lines of text, blinds, a ruler.
fn regularity(values: &[f32]) -> f32 {
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    let values: Vec<f32> = values.iter().map(|v| v - mean).collect();
    let alike = (2..values.len() * 2 / 5).map(|along| likeness(&values[along..], &values[..values.len() - along]));
    // Next to itself, everything looks alike.
    alike.skip_while(|alike| *alike > 0.1).fold(0.0, f32::max)
}

/// How alike two rows are: 1 if one is the other, brighter or with more contrast.
fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let (mut both, mut left, mut right) = (0.0, 0.0, 0.0);
    for (a, b) in a.iter().zip(b) {
        both += a * b;
        left += a * a;
        right += b * b;
    }
    both / (left * right).sqrt().max(1.0)
}

/// Takes away slow changes, such as a shadow.
fn without_shade(row: &[f32], reach: usize) -> Vec<f32> {
    let mut sums = vec![0.0; row.len() + 1];
    for (i, v) in row.iter().enumerate() {
        sums[i + 1] = sums[i] + v;
    }
    let nearby = |i: usize| {
        let (from, to) = (i.saturating_sub(reach), (i + reach + 1).min(row.len()));
        (sums[to] - sums[from]) / (to - from) as f32
    };
    row.iter().enumerate().map(|(i, v)| v - nearby(i)).collect()
}
