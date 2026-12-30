//! Chance that can be repeated: the same seed always gives the same photo.

pub struct Chance(u64);

impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    pub fn happens(&mut self, share: f32) -> bool {
        self.between(0.0, 1.0) < share
    }

    pub fn sign(&mut self) -> f32 {
        if self.happens(0.5) { 1.0 } else { -1.0 }
    }

    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }

    /// Bell-shaped, around 0 and with a spread of 1.
    pub fn bell(&mut self) -> f32 {
        let far = (-2.0 * self.between(1e-6, 1.0).ln()).sqrt();
        far * self.between(0.0, std::f32::consts::TAU).cos()
    }
}

pub fn mix(value: u64) -> u64 {
    let value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

pub fn hash(text: &str) -> u64 {
    text.bytes().fold(0xCBF2_9CE4_8422_2325, |sum, byte| mix(sum ^ byte as u64))
}

/// Smooth random hills from 0 to 1, about one per unit of length.
pub fn hills(seed: u64, x: f32, y: f32) -> f32 {
    let corner = |x: f32, y: f32| (mix(seed ^ ((x as i32 as u32 as u64) << 32 | y as i32 as u32 as u64)) >> 40) as f32 / (1u64 << 24) as f32;
    let (left, top) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (right, down) = (ease(x - left), ease(y - top));
    let row = |y: f32| corner(left, y) * (1.0 - right) + corner(left + 1.0, y) * right;
    row(top) * (1.0 - down) + row(top + 1.0) * down
}
