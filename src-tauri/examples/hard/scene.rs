//! The product in space: how it is bent, how the camera sees it, and what is
//! mirrored in it. Lengths are in squares of the code (its narrowest bar), from
//! the middle of the code: right, down, and towards the camera.

use crate::chance::{hills, Chance};

pub type Vector = [f32; 3];

fn dot(a: Vector, b: Vector) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn plus(a: Vector, b: Vector, times: f32) -> Vector {
    std::array::from_fn(|i| a[i] + b[i] * times)
}

fn unit(a: Vector) -> Vector {
    let length = dot(a, a).sqrt();
    a.map(|v| v / length)
}

fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// A straight sharp bend through a point.
#[derive(Clone, Copy)]
pub struct Fold {
    pub at: (f32, f32),
    pub angle: f32,
    /// How steep both sides are, and how round the top is.
    pub slope: f32,
    pub round: f32,
    /// How far from the fold the surface is flat again.
    pub reach: f32,
}

impl Fold {
    pub fn distance(&self, x: f32, y: f32) -> f32 {
        let (sin, cos) = self.angle.sin_cos();
        (y - self.at.1) * cos - (x - self.at.0) * sin
    }
}

pub enum Shape {
    /// Around a bottle or can that stands upright, or lies on its side.
    Bottle { radius: f32, upright: bool },
    /// Flat, or wavy like a bag. A wave is its two steps, its start and height.
    Sheet { waves: Vec<[f32; 4]>, folds: Vec<Fold> },
}

impl Shape {
    /// Height above the flat, or nothing beside a bottle.
    fn height(&self, x: f32, y: f32) -> Option<f32> {
        match self {
            Shape::Bottle { radius, upright } => {
                let across = if *upright { x } else { y };
                let left = radius * radius - across * across;
                (left > 0.0).then(|| left.sqrt() - radius)
            }
            Shape::Sheet { waves, folds } => {
                let waves: f32 = waves.iter().map(|w| w[3] * (w[0] * x + w[1] * y + w[2]).sin()).sum();
                let folds: f32 = folds
                    .iter()
                    .map(|fold| {
                        let far = fold.distance(x, y).hypot(fold.round);
                        fold.slope * fold.reach * (-far / fold.reach).exp()
                    })
                    .sum();
                Some(waves + folds)
            }
        }
    }

    /// From the flat label to the bent one.
    fn bend(&self, u: f32, v: f32) -> Vector {
        let (x, y) = match self {
            Shape::Bottle { radius, upright: true } => ((u / radius).sin() * radius, v),
            Shape::Bottle { radius, upright: false } => (u, (v / radius).sin() * radius),
            Shape::Sheet { .. } => (u, v),
        };
        [x, y, self.height(x, y).unwrap_or(0.0)]
    }

    /// And back.
    fn unbend(&self, x: f32, y: f32) -> (f32, f32) {
        match self {
            Shape::Bottle { radius, upright: true } => ((x / radius).asin() * radius, y),
            Shape::Bottle { radius, upright: false } => (x, (y / radius).asin() * radius),
            Shape::Sheet { .. } => (x, y),
        }
    }

    fn normal(&self, x: f32, y: f32) -> Vector {
        let step = 0.25;
        let slope = |ahead: Option<f32>, behind: Option<f32>| match (ahead, behind) {
            (Some(ahead), Some(behind)) => (ahead - behind) / (2.0 * step),
            _ => 0.0,
        };
        let across = slope(self.height(x + step, y), self.height(x - step, y));
        let down = slope(self.height(x, y + step), self.height(x, y - step));
        unit([-across, -down, 1.0])
    }
}

pub struct Camera {
    pub width: u32,
    pub height: u32,
    /// Pixels for a length as long as its distance.
    pub zoom: f32,
    pub at: Vector,
    forward: Vector,
    right: Vector,
    down: Vector,
}

impl Camera {
    /// `tilt` away from straight on, towards `side`; `roll` turns the picture.
    pub fn new(size: (u32, u32), zoom: f32, distance: f32, aim: (f32, f32), tilt: f32, side: f32, roll: f32) -> Self {
        let from = [tilt.sin() * side.cos(), tilt.sin() * side.sin(), tilt.cos()];
        let forward = from.map(|v| -v);
        let right = unit(cross(forward, [0.0, 1.0, 0.0]));
        let down = cross(forward, right).map(|v| -v);
        let (sin, cos) = roll.sin_cos();
        Self {
            width: size.0,
            height: size.1,
            zoom,
            at: plus([aim.0, aim.1, 0.0], from, distance),
            forward,
            right: std::array::from_fn(|i| right[i] * cos + down[i] * sin),
            down: std::array::from_fn(|i| down[i] * cos - right[i] * sin),
        }
    }

    fn towards(&self, x: f32, y: f32) -> Vector {
        let ahead = self.forward.map(|v| v * self.zoom);
        plus(plus(ahead, self.right, x - self.width as f32 / 2.0), self.down, y - self.height as f32 / 2.0)
    }

    /// Where in the photo a place on the flat label is seen.
    pub fn seen_at(&self, shape: &Shape, u: f32, v: f32) -> (f32, f32) {
        let from_camera = plus(shape.bend(u, v), self.at, -1.0);
        let scale = self.zoom / dot(from_camera, self.forward);
        (self.width as f32 / 2.0 + dot(from_camera, self.right) * scale, self.height as f32 / 2.0 + dot(from_camera, self.down) * scale)
    }
}

/// What a point of the photo shows.
pub struct Seen {
    /// The place on the flat label.
    pub u: f32,
    pub v: f32,
    pub normal: Vector,
    /// The direction a mirror here would show, as a slope.
    pub mirrored: (f32, f32),
}

/// What is seen at a point of the photo, or nothing beside the product.
/// `ripples` are small dents in a film over the label.
pub fn look(camera: &Camera, shape: &Shape, ripples: &[[f32; 4]], x: f32, y: f32) -> Option<Seen> {
    let ray = camera.towards(x, y);
    // Walk to the surface: guess its height, go there, look at the real height.
    let mut height = 0.0;
    let mut place = [0.0; 3];
    for _ in 0..12 {
        place = plus(camera.at, ray, (height - camera.at[2]) / ray[2]);
        let real = shape.height(place[0], place[1])?;
        if (real - height).abs() < 0.01 {
            break;
        }
        height += (real - height) * 0.8;
    }
    let (u, v) = shape.unbend(place[0], place[1]);
    let normal = shape.normal(place[0], place[1]);
    Some(Seen { u, v, normal, mirrored: mirrored(camera, place, normal, ripples) })
}

fn mirrored(camera: &Camera, place: Vector, normal: Vector, ripples: &[[f32; 4]]) -> (f32, f32) {
    let mut film = normal;
    for ripple in ripples {
        let slope = ripple[3] * (ripple[0] * place[0] + ripple[1] * place[1] + ripple[2]).cos();
        let length = ripple[0].hypot(ripple[1]);
        film = plus(film, [ripple[0] / length, ripple[1] / length, 0.0], slope);
    }
    let film = unit(film);
    let to_camera = unit(plus(camera.at, place, -1.0));
    let light = plus(to_camera.map(|v| -v), film, 2.0 * dot(film, to_camera));
    let ahead = light[2].max(0.05);
    (light[0] / ahead, light[1] / ahead)
}

/// How much the direction mirrored in the label changes from one square of the
/// code to the next, sideways and downwards.
pub fn mirror_slopes(camera: &Camera, shape: &Shape, at: (f32, f32)) -> [(f32, f32); 2] {
    let direction = |u: f32, v: f32| {
        let place = shape.bend(u, v);
        mirrored(camera, place, shape.normal(place[0], place[1]), &[])
    };
    let slope = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0) / 2.0, (a.1 - b.1) / 2.0);
    [
        slope(direction(at.0 + 1.0, at.1), direction(at.0 - 1.0, at.1)),
        slope(direction(at.0, at.1 + 1.0), direction(at.0, at.1 - 1.0)),
    ]
}

#[derive(Clone, Copy)]
pub enum Outline {
    /// A lamp tube or the edge of a bright window: half its width and length.
    Line { half_width: f32, half_length: f32 },
    Round { radius: f32 },
    /// A window with bars between its panes.
    Window { half_width: f32, half_height: f32, panes: (f32, f32), bar: f32 },
}

/// Something bright that is mirrored in the label.
pub struct Lamp {
    pub outline: Outline,
    pub angle: f32,
    /// How gradually its edge fades, in squares of the code.
    pub soft: f32,
    /// 1 is as bright as the paper itself.
    pub strength: f32,
    direction: (f32, f32),
    /// Turns a change of direction into a distance on the label.
    to_label: [f32; 4],
}

impl Lamp {
    /// A lamp placed so that its mirror image lies on the label at `at`.
    pub fn new(outline: Outline, angle: f32, soft: f32, strength: f32, at: (f32, f32), camera: &Camera, shape: &Shape) -> Self {
        let place = shape.bend(at.0, at.1);
        let direction = mirrored(camera, place, shape.normal(place[0], place[1]), &[]);
        let [across, down] = mirror_slopes(camera, shape, at);
        // Where a wavy sheet acts as a flat or hollow mirror, the image would be
        // endless. A little is added to keep its size.
        let steady = match shape {
            Shape::Bottle { .. } => 0.0,
            Shape::Sheet { .. } => 0.05 * (across.0 * across.0 + across.1 * across.1).max(down.0 * down.0 + down.1 * down.1),
        };
        let (a, b, d) = (across.0 * across.0 + across.1 * across.1 + steady, across.0 * down.0 + across.1 * down.1, down.0 * down.0 + down.1 * down.1 + steady);
        let whole = (a * d - b * b).max(1e-12);
        let to_label = [
            (d * across.0 - b * down.0) / whole,
            (d * across.1 - b * down.1) / whole,
            (a * down.0 - b * across.0) / whole,
            (a * down.1 - b * across.1) / whole,
        ];
        Self { outline, angle, soft, strength, direction, to_label }
    }

    /// How bright the lamp is in the direction that a place on the label mirrors.
    pub fn light(&self, mirrored: (f32, f32)) -> f32 {
        let (dx, dy) = (mirrored.0 - self.direction.0, mirrored.1 - self.direction.1);
        let m = self.to_label;
        let (u, v) = (m[0] * dx + m[1] * dy, m[2] * dx + m[3] * dy);
        let (sin, cos) = self.angle.sin_cos();
        let (along, across) = (u * cos + v * sin, v * cos - u * sin);
        let edge = |inside: f32, soft: f32| 1.0 / (1.0 + (-1.7 * inside / soft).exp());
        let (shape, size, far) = match self.outline {
            Outline::Line { half_width, half_length } => (
                edge(half_width - across.abs(), self.soft) * edge(half_length - along.abs(), self.soft * 4.0),
                half_width,
                across.abs().max(along.abs() - half_length),
            ),
            Outline::Round { radius } => (edge(radius - along.hypot(across), self.soft), radius, along.hypot(across)),
            Outline::Window { half_width, half_height, panes, bar } => {
                let pane = |at: f32, half: f32, count: f32| {
                    let step = 2.0 * half / count;
                    let from_bar = ((at + half) / step).fract().abs();
                    let from_bar = from_bar.min(1.0 - from_bar) * step;
                    edge(half - at.abs(), self.soft) * edge(from_bar - bar / 2.0, self.soft)
                };
                (pane(along, half_width, panes.0) * pane(across, half_height, panes.1), half_width.min(half_height), along.hypot(across))
            }
        };
        // Glossy print always spreads a little of the light around.
        let haze = 0.05 / (1.0 + (far / (size * 2.5 + self.soft * 2.0)).powi(2));
        self.strength * (shape * 0.95 + haze)
    }
}

/// Damage to the print: a slightly bent line where the ink is gone, or dirt is.
pub struct Scratch {
    pub at: (f32, f32),
    pub angle: f32,
    pub curve: f32,
    pub width: f32,
    pub half_length: f32,
    pub dark: bool,
    pub seed: u64,
}

impl Scratch {
    pub fn random(size: (f32, f32), width: f32, angle: f32, chance: &mut Chance) -> Self {
        let longest = size.0.max(size.1);
        Self {
            at: (size.0 * chance.between(-0.4, 0.4), size.1 * chance.between(-0.4, 0.4)),
            angle,
            curve: chance.between(-0.6, 0.6) / longest,
            width,
            half_length: longest * chance.between(0.25, 0.8),
            dark: chance.happens(0.2),
            seed: chance.next(),
        }
    }

    pub fn covers(&self, u: f32, v: f32) -> bool {
        let (sin, cos) = self.angle.sin_cos();
        let (du, dv) = (u - self.at.0, v - self.at.1);
        let along = du * cos + dv * sin;
        let across = dv * cos - du * sin - self.curve * along * along;
        // Scratches are uneven, and skip here and there.
        let width = self.width * (1.3 * hills(self.seed, along / 3.0, 0.0) + 0.7 * hills(self.seed, along / 0.7, across) - 0.15);
        along.abs() < self.half_length && across.abs() < width / 2.0
    }
}
