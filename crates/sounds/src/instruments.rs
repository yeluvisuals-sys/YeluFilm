//! The instruments the music is played on. Each function gives one note or one hit.

use std::f32::consts::TAU;

use crate::dsp::{Filter, Mix, Rng, SR, Saw, decay, envelope, fill, pitch, samples, sine};

/// A felt-like piano: overtones that die away faster the higher they are.
pub(crate) fn piano(note: f32, length: f32, strength: f32) -> Vec<f32> {
    let f = pitch(note);
    let body = (220.0 / f).powf(0.45).clamp(0.25, 2.2);
    let bright = 1.55 - 0.45 * strength;
    let seconds = length + 0.5;
    let mut hammer = Filter::default();
    let mut rng = Rng::new(note as u32 + 7);
    let mut sound = fill(seconds, |t| hammer.run(rng.noise(), 900.0, 1.0).low * decay(t, 0.012) * 0.5);
    for n in (1..=14).map(|n| n as f32) {
        let high = f * n * (1.0 + 0.0004 * n * n).sqrt();
        if high > 14_000.0 {
            break;
        }
        let gain = 0.35 * n.powf(-bright) * if n == 7.0 { 0.3 } else { 1.0 };
        let fade = decay(1.0 / SR, 2.2 * body / (1.0 + 0.32 * (n - 1.0)));
        // two strings a hair apart
        ring(&mut sound, high, fade, gain, 0.0);
        ring(&mut sound, high * 1.0009, fade, gain * 0.6, 0.37 * n);
    }
    for (i, x) in sound.iter_mut().enumerate() {
        *x *= strength * envelope(i as f32 / SR, 0.003, length, 0.45);
    }
    sound
}

/// Adds a fading sine: a turning point needs four multiplications a sample instead of a sine and a power.
fn ring(sound: &mut [f32], freq: f32, fade: f32, gain: f32, start: f32) {
    let (sin, cos) = (TAU * freq / SR).sin_cos();
    let (turn_x, turn_y) = (cos * fade, sin * fade);
    let (mut y, mut x) = (TAU * start).sin_cos();
    for out in sound {
        *out += y * gain;
        (x, y) = (x * turn_x - y * turn_y, x * turn_y + y * turn_x);
    }
}

/// An electric piano: a soft bell over a round tone.
pub(crate) fn electric_piano(note: f32, length: f32, strength: f32) -> Vec<f32> {
    let f = pitch(note);
    fill(length + 0.35, |t| {
        let tine = sine(f * 14.0, t) * decay(t, 0.06) * 0.35 * strength;
        let body = (TAU * (f * t).fract() + (sine(f, t) * 1.3 * strength + tine) * decay(t, 0.9)).sin();
        body * decay(t, 1.6) * strength * envelope(t, 0.004, length, 0.3) * (1.0 + 0.12 * sine(4.6, t))
    })
}

/// A plucked string (Karplus and Strong's): `soft` 0 is steel, 1 is nylon.
pub(crate) fn plucked(note: f32, length: f32, soft: f32, seed: u32) -> Vec<f32> {
    let f = pitch(note);
    let period = SR / f - 0.5;
    let whole = (period as usize).max(2);
    let part = period - whole as f32;
    let mut rng = Rng::new(seed);
    let mut filter = Filter::default();
    let mut line: Vec<f32> = (0..=whole).map(|_| filter.run(rng.noise(), 7000.0 - 5200.0 * soft, 0.7).low).collect();
    let mean = line.iter().sum::<f32>() / line.len() as f32;
    line.iter_mut().for_each(|x| *x -= mean);
    let loss = 0.5f32.powf(1.0 / (f * (0.9 - 0.35 * soft))).min(0.9995);
    let (mut at, mut last) = (0, 0.0f32);
    fill(length + 0.12, |t| {
        let n = line.len();
        let now = line[at];
        let next = line[(at + 1) % n];
        // read between two samples, so the string is in tune
        let x = next * (1.0 - part) + now * part;
        line[at] = (x + last) * 0.5 * loss;
        last = x;
        at = (at + 1) % n;
        x * 1.6 * envelope(t, 0.001, length, 0.12)
    })
}

/// How a held chord sounds: seconds to come up, seconds to go, and how open the filter is.
#[derive(Clone, Copy)]
pub(crate) struct Voicing {
    pub(crate) attack: f32,
    pub(crate) release: f32,
    pub(crate) cutoff: f32,
}

/// Warm layers of detuned saws, wide over both channels.
pub(crate) fn pad(mix: &mut Mix, at: f32, notes: &[f32], length: f32, voicing: Voicing, gain: f32) {
    let seconds = length + voicing.release;
    for (index, note) in notes.iter().enumerate() {
        let f = pitch(*note);
        for (side, pan) in [(0, -0.75), (1, 0.75)] {
            let seed = (index * 2 + side) as f32;
            let mut saws: Vec<(Saw, f32)> = [-0.0045, 0.0007, 0.0052]
                .iter()
                .enumerate()
                .map(|(i, d)| (Saw::new((seed * 0.37 + i as f32 * 0.29).fract()), 1.0 + d * (1.0 + 0.1 * seed)))
                .collect();
            let (mut one, mut two) = (Filter::default(), Filter::default());
            let sound = fill(seconds, |t| {
                let sway = 1.0 + 0.0016 * sine(0.31 + 0.07 * seed, t);
                let x: f32 = saws.iter_mut().map(|(saw, detune)| saw.next(f * *detune * sway)).sum();
                let cutoff = voicing.cutoff * (1.0 + 0.25 * sine(0.13, t + seed));
                let x = one.run(x, cutoff, 0.6).low;
                two.run(x, cutoff * 1.4, 0.6).low * envelope(t, voicing.attack, length, voicing.release)
            });
            mix.add(at, &sound, gain * 0.2, pan);
        }
    }
}

/// A round bass with a little grit.
pub(crate) fn bass(note: f32, length: f32, strength: f32) -> Vec<f32> {
    let f = pitch(note);
    fill(length + 0.08, |t| {
        let x = sine(f, t) + 0.35 * sine(f * 2.0, t) * decay(t, 0.25) + 0.12 * sine(f * 3.0, t) * decay(t, 0.12);
        (x * 1.3).tanh() * strength * decay(t, 1.4) * envelope(t, 0.005, length, 0.08)
    })
}

/// A saw bass whose filter closes after the attack.
pub(crate) fn synth_bass(note: f32, length: f32, strength: f32) -> Vec<f32> {
    let f = pitch(note);
    let (mut a, mut b, mut filter) = (Saw::new(0.0), Saw::new(0.4), Filter::default());
    fill(length + 0.06, |t| {
        let x = a.next(f) + b.next(f * 1.006) + 0.8 * sine(f, t);
        filter.run(x, 260.0 + 1500.0 * decay(t, 0.09) * strength, 1.1).low * 0.6 * strength * envelope(t, 0.003, length, 0.06)
    })
}

/// The long, deep drum bass of trap; it starts a little high and falls to its note.
pub(crate) fn deep_bass(note: f32, length: f32, strength: f32) -> Vec<f32> {
    let f = pitch(note);
    let mut phase = 0.0f32;
    fill(length + 0.15, |t| {
        phase = (phase + f * (1.0 + 1.6 * decay(t, 0.018)) / SR).fract();
        ((TAU * phase).sin() * 1.9).tanh() * strength * decay(t, 1.1) * envelope(t, 0.002, length, 0.15)
    })
}

/// A glassy bell.
pub(crate) fn bell(note: f32, length: f32, strength: f32) -> Vec<f32> {
    let f = pitch(note);
    fill(length, |t| {
        let index = 1.8 * strength * decay(t, 0.35);
        let x = (TAU * (f * t).fract() + index * sine(f * 3.5, t)).sin() + 0.3 * sine(f * 2.0, t) * decay(t, 0.3);
        x * strength * decay(t, length * 0.3) * envelope(t, 0.002, length * 0.8, length * 0.2)
    })
}

/// A short pluck of detuned saws, the lead of the dance tracks.
pub(crate) fn synth_pluck(note: f32, length: f32, strength: f32) -> Vec<f32> {
    let f = pitch(note);
    let mut saws: Vec<(Saw, f32)> = [0.994, 1.0, 1.006].iter().enumerate().map(|(i, d)| (Saw::new(i as f32 * 0.3), *d)).collect();
    let mut filter = Filter::default();
    fill(length + 0.15, |t| {
        let x: f32 = saws.iter_mut().map(|(saw, d)| saw.next(f * *d)).sum();
        filter.run(x, 500.0 + 5200.0 * strength * decay(t, 0.11), 1.0).low * 0.35 * strength * envelope(t, 0.002, length, 0.15)
    })
}

/// A sung synthesizer line with vibrato.
pub(crate) fn lead(note: f32, length: f32, strength: f32) -> Vec<f32> {
    let f = pitch(note);
    let (mut a, mut b, mut filter) = (Saw::new(0.0), Saw::new(0.5), Filter::default());
    fill(length + 0.2, |t| {
        let f = f * (1.0 + 0.005 * sine(5.2, t) * (t * 2.5).min(1.0));
        let x = a.next(f) + b.next(f * 1.004);
        filter.run(x, 2400.0, 0.8).low * 0.35 * strength * envelope(t, 0.02, length, 0.2)
    })
}

/// Short bowed strings, for the driving pulse of the film tracks.
pub(crate) fn short_strings(note: f32, strength: f32) -> Vec<f32> {
    let f = pitch(note);
    let mut saws: Vec<(Saw, f32)> = [0.996, 0.999, 1.002, 1.005].iter().enumerate().map(|(i, d)| (Saw::new(i as f32 * 0.23), *d)).collect();
    let mut filter = Filter::default();
    fill(0.3, |t| {
        let x: f32 = saws.iter_mut().map(|(saw, d)| saw.next(f * *d)).sum();
        filter.run(x, 900.0 + 2600.0 * strength, 0.7).low * 0.22 * strength * decay(t, 0.09) * envelope(t, 0.012, 0.22, 0.08)
    })
}

// ------------------------------------------------------------------------------------------------------ drums

pub(crate) fn kick(punch: f32) -> Vec<f32> {
    let mut phase = 0.0f32;
    fill(0.45, |t| {
        phase = (phase + (46.0 + 150.0 * punch * decay(t, 0.028)) / SR).fract();
        let click = decay(t, 0.003) * 0.35 * punch;
        ((TAU * phase).sin() * 1.4).tanh() * decay(t, 0.14) * envelope(t, 0.001, 0.36, 0.09) + click
    })
}

pub(crate) fn snare(tone: f32, tail: f32) -> Vec<f32> {
    let mut rng = Rng::new(91);
    let mut filter = Filter::default();
    fill(0.12 + tail * 3.0, |t| {
        let rattle = filter.run(rng.noise(), 1900.0, 0.8);
        (rattle.high * 0.55 + rattle.band * 0.4) * decay(t, tail) + (sine(tone, t) + 0.5 * sine(tone * 1.6, t)) * decay(t, 0.05) * 0.7
    })
}

/// A few hands that are not quite together.
pub(crate) fn clap() -> Vec<f32> {
    let mut rng = Rng::new(17);
    let mut filter = Filter::default();
    fill(0.35, |t| {
        let hands: f32 = [0.0, 0.011, 0.021].iter().filter(|at| t >= **at).map(|at| decay(t - at, 0.006)).sum();
        let tail = if t > 0.028 { decay(t - 0.028, 0.07) * 0.8 } else { 0.0 };
        filter.run(rng.noise(), 1350.0, 1.6).band * (hands + tail) * 0.9
    })
}

pub(crate) fn hat(tail: f32) -> Vec<f32> {
    let mut rng = Rng::new(5);
    let mut filter = Filter::default();
    fill(tail * 5.0, |t| filter.run(rng.noise(), 8200.0, 0.9).high * decay(t, tail) * 0.55)
}

pub(crate) fn shaker() -> Vec<f32> {
    let mut rng = Rng::new(29);
    let mut filter = Filter::default();
    fill(0.12, |t| filter.run(rng.noise(), 6200.0, 1.2).band * envelope(t, 0.025, 0.04, 0.08) * 0.5)
}

/// A big low drum in a hall.
pub(crate) fn big_drum(strength: f32) -> Vec<f32> {
    let mut rng = Rng::new(43);
    let mut filter = Filter::default();
    let mut phase = 0.0f32;
    fill(1.1, |t| {
        phase = (phase + (58.0 + 45.0 * decay(t, 0.05)) / SR).fract();
        let skin = filter.run(rng.noise(), 420.0, 0.8).low * decay(t, 0.05) * 1.2;
        ((TAU * phase).sin() * decay(t, 0.28) * 1.3 + skin).tanh() * strength
    })
}

pub(crate) fn crash() -> Vec<f32> {
    let mut rng = Rng::new(67);
    let mut filter = Filter::default();
    fill(2.6, |t| filter.run(rng.noise(), 5200.0, 0.7).high * decay(t, 0.7) * envelope(t, 0.002, 1.6, 1.0) * 0.4)
}

/// Noise that opens up towards its end, before a new part of the music.
pub(crate) fn sweep_up(seconds: f32) -> Vec<f32> {
    let mut rng = Rng::new(71);
    let mut filter = Filter::default();
    let n = samples(seconds) as f32 / SR;
    fill(seconds, |t| {
        let x = t / n.max(0.01);
        filter.run(rng.noise(), 400.0 + 7000.0 * x * x, 1.4).band * x * x * 0.35
    })
}
