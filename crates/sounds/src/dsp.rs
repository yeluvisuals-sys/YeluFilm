//! The building blocks every sound is made of: random numbers that are the same each time, oscillators, filters,
//! a stereo mix and a reverb.

use std::f32::consts::{PI, TAU};

/// Samples a second of every sound.
pub const RATE: u32 = 48_000;
pub(crate) const SR: f32 = RATE as f32;

/// Seconds as a number of samples.
pub(crate) fn samples(seconds: f32) -> usize {
    (seconds.max(0.0) * SR) as usize
}

/// A small random generator (xorshift): one seed always gives one sound.
#[derive(Clone)]
pub(crate) struct Rng(u32);

impl Rng {
    pub(crate) fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    /// From 0 up to 1.
    pub(crate) fn unit(&mut self) -> f32 {
        (self.next() >> 8) as f32 / 16_777_216.0
    }
    /// From -1 to 1: white noise.
    pub(crate) fn noise(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
    pub(crate) fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f32) as usize).min(n.saturating_sub(1))
    }
    pub(crate) fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }
}

/// A sawtooth without the harsh overtones of a naive one (polyBLEP).
pub(crate) struct Saw {
    phase: f32,
}

impl Saw {
    pub(crate) fn new(phase: f32) -> Self {
        Self { phase }
    }
    pub(crate) fn next(&mut self, freq: f32) -> f32 {
        let step = (freq / SR).clamp(1e-6, 0.5);
        self.phase += step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let t = self.phase;
        let blep = if t < step {
            let x = t / step;
            x + x - x * x - 1.0
        } else if t > 1.0 - step {
            let x = (t - 1.0) / step;
            x * x + x + x + 1.0
        } else {
            0.0
        };
        2.0 * t - 1.0 - blep
    }
}

/// A state-variable filter; `low`, `band` and `high` of one input at once.
#[derive(Default, Clone)]
pub(crate) struct Filter {
    a: f32,
    b: f32,
}

pub(crate) struct Bands {
    pub(crate) low: f32,
    pub(crate) band: f32,
    pub(crate) high: f32,
}

impl Filter {
    /// `q` 0.7 is neutral; higher rings at `cutoff`.
    pub(crate) fn run(&mut self, x: f32, cutoff: f32, q: f32) -> Bands {
        let g = (PI * cutoff.clamp(10.0, SR * 0.45) / SR).tan();
        let k = 1.0 / q.max(0.1);
        let v1 = (self.a + g * (x - self.b)) / (1.0 + g * (g + k));
        let v2 = self.b + g * v1;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        Bands { low: v2, band: v1 * k, high: x - k * v1 - v2 }
    }
}

/// Rises over `attack` seconds and, from `hold` on, fades over `release` seconds.
pub(crate) fn envelope(t: f32, attack: f32, hold: f32, release: f32) -> f32 {
    let up = (t / attack.max(1e-4)).min(1.0);
    let down = 1.0 - ((t - hold) / release.max(1e-4)).clamp(0.0, 1.0);
    up * down * down
}

/// An exponential fade that has lost 63 % after `tau` seconds.
pub(crate) fn decay(t: f32, tau: f32) -> f32 {
    (-t / tau.max(1e-4)).exp()
}

pub(crate) fn sine(freq: f32, t: f32) -> f32 {
    (TAU * (freq * t).fract()).sin()
}

/// The pitch of a MIDI note number.
pub(crate) fn pitch(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

/// Fills `seconds` of sound from a function of the time.
pub(crate) fn fill(seconds: f32, mut f: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..samples(seconds)).map(|i| f(i as f32 / SR)).collect()
}

/// Two channels that sounds are added to.
#[derive(Clone, Default)]
pub(crate) struct Mix {
    pub(crate) left: Vec<f32>,
    pub(crate) right: Vec<f32>,
}

impl Mix {
    pub(crate) fn new(seconds: f32) -> Self {
        let n = samples(seconds);
        Self { left: vec![0.0; n], right: vec![0.0; n] }
    }

    /// One sound on both channels.
    pub(crate) fn mono(sound: Vec<f32>) -> Self {
        Self { right: sound.clone(), left: sound }
    }

    pub(crate) fn len(&self) -> usize {
        self.left.len()
    }

    /// Adds `sound` at `at` seconds. `pan` runs from -1 (left) to 1 (right). What falls outside is dropped.
    pub(crate) fn add(&mut self, at: f32, sound: &[f32], gain: f32, pan: f32) {
        let angle = (pan.clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
        let (l, r) = (gain * angle.cos() * std::f32::consts::SQRT_2, gain * angle.sin() * std::f32::consts::SQRT_2);
        let start = samples(at).min(self.len());
        for ((x, left), right) in sound.iter().zip(&mut self.left[start..]).zip(&mut self.right[start..]) {
            *left += x * l;
            *right += x * r;
        }
    }

    /// Adds another mix over this one from the start.
    pub(crate) fn over(&mut self, other: &Mix, gain: f32) {
        for (a, b) in [(&mut self.left, &other.left), (&mut self.right, &other.right)] {
            for (x, y) in a.iter_mut().zip(b) {
                *x += y * gain;
            }
        }
    }

    /// Changes both channels by a function of the time and the sample.
    pub(crate) fn shape(&mut self, f: impl Fn(f32, f32) -> f32) {
        for channel in [&mut self.left, &mut self.right] {
            for (i, x) in channel.iter_mut().enumerate() {
                *x = f(i as f32 / SR, *x);
            }
        }
    }

    pub(crate) fn low_pass(&mut self, cutoff: f32) {
        for channel in [&mut self.left, &mut self.right] {
            let mut filter = Filter::default();
            channel.iter_mut().for_each(|x| *x = filter.run(*x, cutoff, 0.7).low);
        }
    }

    pub(crate) fn high_pass(&mut self, cutoff: f32) {
        for channel in [&mut self.left, &mut self.right] {
            let mut filter = Filter::default();
            channel.iter_mut().for_each(|x| *x = filter.run(*x, cutoff, 0.7).high);
        }
    }

    /// Lifts or lowers what lies below 120 Hz and above 2.5 kHz.
    pub(crate) fn tone(&mut self, low: f32, high: f32) {
        for channel in [&mut self.left, &mut self.right] {
            let (mut under, mut above) = (Filter::default(), Filter::default());
            channel.iter_mut().for_each(|x| *x += under.run(*x, 120.0, 0.6).low * (low - 1.0) + above.run(*x, 2500.0, 0.6).high * (high - 1.0));
        }
    }

    /// Repeats that jump from side to side, each softer than the last.
    pub(crate) fn echo(&mut self, seconds: f32, feedback: f32, gain: f32) {
        let d = samples(seconds).max(1);
        let mut wet = Mix { left: vec![0.0; self.len()], right: vec![0.0; self.len()] };
        for i in d..self.len() {
            wet.left[i] = self.right[i - d] + wet.right[i - d] * feedback;
            wet.right[i] = self.left[i - d] + wet.left[i - d] * feedback;
        }
        self.over(&wet, gain);
    }

    /// The room around a sound: `size` 0 is small, 1 is a hall.
    pub(crate) fn room(&self, size: f32) -> Mix {
        let mut out = Mix {
            left: reverb(&self.left, size, 0),
            right: reverb(&self.right, size, 23),
        };
        out.high_pass(160.0);
        out
    }

    /// Brings the sound to one loudness and keeps every peak below full scale.
    pub(crate) fn finish(mut self, loudness: f32) -> Mix {
        let n = self.len().max(1) as f32;
        let mean = self.left.iter().chain(&self.right).sum::<f32>() / (2.0 * n);
        // loudness of the parts that sound: the loudest quarter of the 100 ms blocks
        let mut blocks: Vec<f32> = self
            .left
            .chunks(4800)
            .zip(self.right.chunks(4800))
            .map(|(l, r)| l.iter().chain(r).map(|x| (x - mean) * (x - mean)).sum::<f32>() / (2 * l.len()) as f32)
            .collect();
        blocks.sort_by(|a, b| b.total_cmp(a));
        blocks.truncate((blocks.len() / 4).max(1));
        let rms = (blocks.iter().sum::<f32>() / blocks.len().max(1) as f32).sqrt();
        let gain = loudness / rms.max(1e-6);
        // straight up to 0.6, then bent softly towards 0.94
        self.shape(|_, x| {
            let x = (x - mean) * gain;
            if x.abs() <= 0.6 { x } else { x.signum() * (0.6 + 0.34 * ((x.abs() - 0.6) / 0.34).tanh()) }
        });
        let n = self.len();
        let edge = samples(0.004).min(n / 2);
        for channel in [&mut self.left, &mut self.right] {
            for i in 0..edge {
                let g = i as f32 / edge as f32;
                channel[i] *= g;
                channel[n - 1 - i] *= g;
            }
        }
        self
    }
}

/// Eight damped combs and four all-passes (Schroeder's reverberator).
fn reverb(input: &[f32], size: f32, spread: usize) -> Vec<f32> {
    const COMBS: [usize; 8] = [1214, 1293, 1390, 1476, 1547, 1622, 1694, 1760];
    const PASSES: [usize; 4] = [605, 480, 371, 245];
    let feedback = 0.76 + 0.2 * size.clamp(0.0, 1.0);
    let mut out = vec![0.0f32; input.len()];
    for length in COMBS {
        let mut line = vec![0.0f32; length + spread];
        let (mut at, mut damp) = (0, 0.0f32);
        for (x, y) in input.iter().zip(&mut out) {
            let echo = line[at];
            damp = echo * 0.7 + damp * 0.3;
            line[at] = x * 0.06 + damp * feedback;
            *y += echo;
            at = (at + 1) % line.len();
        }
    }
    for length in PASSES {
        let mut line = vec![0.0f32; length + spread];
        let mut at = 0;
        for y in &mut out {
            let echo = line[at];
            let x = *y;
            line[at] = x + echo * 0.5;
            *y = echo - x * 0.5;
            at = (at + 1) % line.len();
        }
    }
    out
}
