//! Six band equalizer.

pub const BANDS: usize = 6;
pub const FREQS: [f32; BANDS] = [60.0, 150.0, 400.0, 1000.0, 2400.0, 15000.0];
/// how far a band can be pushed up or down, in dB
pub const RANGE: f32 = 12.0;

pub const PRESETS: [(&str, [f32; BANDS]); 16] = [
    ("flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("acoustic", [5.0, 3.5, 1.0, 1.5, 3.0, 2.0]),
    ("bass booster", [6.0, 4.5, 1.5, 0.0, 0.0, 0.0]),
    ("bass reducer", [-6.0, -4.5, -1.5, 0.0, 0.0, 0.0]),
    ("classical", [4.0, 3.0, -1.0, -1.0, 1.5, 3.5]),
    ("dance", [4.5, 6.0, 1.0, 2.0, 4.0, 1.0]),
    ("electronic", [4.5, 3.5, -1.0, 1.0, 2.0, 4.5]),
    ("hip-hop", [5.0, 4.0, 0.0, -1.0, 1.5, 3.0]),
    ("jazz", [3.5, 2.0, 1.5, -1.5, 0.5, 3.0]),
    ("loudness", [6.0, 3.0, -1.0, -1.0, 2.0, 5.0]),
    ("pop", [-1.5, 0.0, 3.0, 4.0, 2.0, -1.0]),
    ("r&b", [3.0, 6.0, -1.5, -2.0, 2.0, 3.0]),
    ("rock", [5.0, 3.0, -1.0, -1.0, 2.0, 4.0]),
    ("small speakers", [5.0, 4.0, 1.5, 0.0, -2.0, -3.5]),
    ("treble booster", [0.0, 0.0, 0.0, 1.5, 3.5, 6.0]),
    ("vocal booster", [-2.0, -2.5, 2.5, 4.0, 3.0, 0.0]),
];

#[derive(Clone, Copy)]
struct Coef {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

/// Standard "audio EQ cookbook" filters: a shelf at both ends, bells in between.
fn coef(band: usize, gain: f32, rate: u32) -> Coef {
    let a = 10f32.powf(gain / 40.0);
    // stay below half the sample rate, or the filter is unstable
    let w = std::f32::consts::TAU * FREQS[band].min(rate as f32 * 0.45) / rate as f32;
    let (sin, cos) = w.sin_cos();
    let (b0, b1, b2, a0, a1, a2) = if band == 0 || band == BANDS - 1 {
        let k = 2.0 * a.sqrt() * (sin / 2.0 * std::f32::consts::SQRT_2);
        // +1 for the low shelf, -1 for the high shelf
        let s = if band == 0 { 1.0 } else { -1.0 };
        (
            a * ((a + 1.0) - s * (a - 1.0) * cos + k),
            s * 2.0 * a * ((a - 1.0) - s * (a + 1.0) * cos),
            a * ((a + 1.0) - s * (a - 1.0) * cos - k),
            (a + 1.0) + s * (a - 1.0) * cos + k,
            s * -2.0 * ((a - 1.0) + s * (a + 1.0) * cos),
            (a + 1.0) + s * (a - 1.0) * cos - k,
        )
    } else {
        let alpha = sin / 2.0;
        (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a)
    };
    Coef { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
}

/// The filter of one playing song.
pub struct Filter {
    rate: u32,
    coefs: [Coef; BANDS],
    /// gains in use right now; they move towards the wanted ones so dragging never clicks
    now: [f32; BANDS],
    preamp: f32,
    state: Vec<[[f32; 2]; BANDS]>,
}

impl Filter {
    pub fn new(rate: u32, channels: u16) -> Self {
        Filter {
            rate,
            coefs: [coef(0, 0.0, rate); BANDS],
            now: [0.0; BANDS],
            preamp: 1.0,
            state: vec![[[0.0; 2]; BANDS]; channels.max(1) as usize],
        }
    }

    /// Call every few milliseconds with the wanted gains.
    pub fn update(&mut self, want: [f32; BANDS]) {
        if want == self.now {
            return;
        }
        for i in 0..BANDS {
            let d = want[i] - self.now[i];
            self.now[i] = if d.abs() <= 0.5 { want[i] } else { self.now[i] + 0.5 * d.signum() };
            self.coefs[i] = coef(i, self.now[i], self.rate);
        }
        // turn everything down a little when boosting, to leave room before clipping
        let boost = self.now.iter().fold(0.0f32, |m, g| m.max(*g));
        self.preamp = 10f32.powf(-boost * 0.6 / 20.0);
    }

    pub fn flat(&self) -> bool {
        self.now.iter().all(|g| *g == 0.0)
    }

    pub fn run(&mut self, channel: usize, x: f32) -> f32 {
        let mut v = x * self.preamp;
        for (c, z) in self.coefs.iter().zip(self.state[channel].iter_mut()) {
            let y = c.b0 * v + z[0];
            z[0] = c.b1 * v - c.a1 * y + z[1];
            z[1] = c.b2 * v - c.a2 * y;
            v = y;
        }
        v.clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudness(gains: [f32; BANDS], hz: f32) -> f32 {
        let mut f = Filter::new(48000, 1);
        for _ in 0..100 {
            f.update(gains);
        }
        (0..48000)
            .map(|n| f.run(0, 0.1 * (std::f32::consts::TAU * hz * n as f32 / 48000.0).sin()).abs())
            .skip(4000)
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_band_boosts_its_own_frequency_most() {
        let g = [0.0, 0.0, 0.0, 12.0, 0.0, 0.0];
        assert!(loudness(g, 1000.0) > loudness(g, 60.0) * 2.0);
    }

    #[test]
    fn end_shelves_reach_their_side() {
        assert!(loudness([12.0, 0.0, 0.0, 0.0, 0.0, 0.0], 30.0) > loudness([12.0, 0.0, 0.0, 0.0, 0.0, 0.0], 5000.0) * 2.0);
        assert!(loudness([0.0, 0.0, 0.0, 0.0, 0.0, 12.0], 20000.0) > loudness([0.0, 0.0, 0.0, 0.0, 0.0, 12.0], 500.0) * 2.0);
    }
}
