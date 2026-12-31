//! The music: a style plays a chord progression, bar after bar, with an intro, a main part and an end that fit the
//! length asked for. Nothing here is taken from an existing song.

use crate::catalog::{Style, Tune};
use crate::dsp::{Mix, Rng, samples};
use crate::instruments as play;
use crate::instruments::Voicing;

/// Seconds the last chord may ring after the last bar.
const TAIL: f32 = 3.0;

const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];

/// The place of a bar in the piece: 0 only carries the mood, 1 adds the groove, 2 is everything.
fn intensity(bar: usize, bars: usize) -> u8 {
    let intro = (bars / 8).clamp(1, 4);
    if bar < intro || bar + 1 >= bars {
        return 0;
    }
    // a breath two thirds of the way in, once the piece is long enough
    let rest = (bars * 5 / 8) / 4 * 4;
    if bar < intro * 2 || (bars >= 24 && (rest..rest + 4).contains(&bar)) { 1 } else { 2 }
}

struct Song<'a> {
    tune: &'a Tune,
    beat: f32,
    bars: usize,
    rng: Rng,
    /// The dry sound, and what also goes into the room.
    dry: Mix,
    wet: Mix,
    motif: Vec<(f32, f32, i32)>,
}

/// One bar while it is being played.
#[derive(Clone, Copy)]
struct Bar {
    index: usize,
    at: f32,
    level: u8,
    degree: i32,
}

/// How many bars of `tune` come nearest to `seconds`: whole phrases of four bars once there is room for them.
fn bars_for(tune: &Tune, seconds: f32) -> usize {
    let bar = 240.0 / tune.bpm;
    let bars = ((seconds - TAIL * 0.6) / bar).round().max(2.0) as usize;
    if bars >= 12 { ((bars + 2) / 4) * 4 } else { bars }
}

pub(crate) fn render(tune: &Tune, seconds: f32) -> Mix {
    let bars = bars_for(tune, seconds);
    let beat = 60.0 / tune.bpm;
    let total = bars as f32 * beat * 4.0 + TAIL;
    let mut rng = Rng::new(tune.seed);
    let motif = motif(&mut rng);
    let mut song = Song { tune, beat, bars, rng, dry: Mix::new(total), wet: Mix::new(total), motif };
    for index in 0..bars {
        let degree = tune.chords[index % tune.chords.len()];
        let bar = Bar { index, at: index as f32 * beat * 4.0, level: intensity(index, bars), degree };
        song.play(bar);
        song.transition(bar);
    }
    song.ending(bars as f32 * beat * 4.0);
    song.master()
}

/// Eight eighths over two bars: which beats sound, for how long, and how far from the chord.
fn motif(rng: &mut Rng) -> Vec<(f32, f32, i32)> {
    const RHYTHMS: [&[(f32, f32)]; 5] = [
        &[(0.0, 1.5), (1.5, 0.5), (2.0, 2.0), (4.0, 1.5), (5.5, 0.5), (6.0, 1.0)],
        &[(0.0, 1.0), (1.0, 0.5), (1.5, 1.5), (4.0, 1.0), (5.0, 1.0), (6.0, 2.0)],
        &[(0.5, 0.5), (1.0, 1.0), (2.5, 1.5), (4.5, 0.5), (5.0, 1.0), (6.5, 1.0)],
        &[(0.0, 2.0), (2.0, 1.0), (3.0, 1.0), (4.0, 3.0)],
        &[(0.0, 0.5), (0.5, 0.5), (1.0, 1.0), (2.5, 0.5), (3.0, 1.0), (4.0, 1.0), (6.0, 1.5)],
    ];
    let mut step = [0, 2, 4][rng.below(3)];
    RHYTHMS[rng.below(RHYTHMS.len())]
        .iter()
        .map(|&(at, length)| {
            step = (step + [-2, -1, -1, 1, 1, 2][rng.below(6)]).clamp(-1, 7);
            // the strong beats rest on a note of the chord
            let note = if at % 4.0 == 0.0 { (step / 2) * 2 } else { step };
            (at, length, note)
        })
        .collect()
}

impl Song<'_> {
    /// The note `degree` steps up the scale from the key, as a MIDI number.
    fn note(&self, degree: i32, octave: i32) -> f32 {
        let scale = if self.tune.minor { MINOR } else { MAJOR };
        let step = scale[degree.rem_euclid(7) as usize];
        (self.tune.key + step + 12 * (octave + degree.div_euclid(7))) as f32
    }

    /// The chord's notes near the middle of the keyboard, so that one chord flows into the next.
    fn chord(&self, degree: i32, size: usize) -> Vec<f32> {
        let mut notes: Vec<f32> = (0..size as i32)
            .map(|i| {
                let mut note = self.note(degree + 2 * i, 0);
                while note > 67.0 {
                    note -= 12.0;
                }
                while note < 55.0 {
                    note += 12.0;
                }
                note
            })
            .collect();
        notes.sort_by(f32::total_cmp);
        notes
    }

    fn root(&self, degree: i32) -> f32 {
        let mut note = self.note(degree, -2);
        while note < 31.0 {
            note += 12.0;
        }
        while note > 43.0 {
            note -= 12.0;
        }
        note
    }

    /// Adds a sound dry and sends `room` of it into the reverb.
    fn put(&mut self, at: f32, sound: &[f32], gain: f32, (pan, room): (f32, f32)) {
        self.dry.add(at, sound, gain, pan);
        if room > 0.0 {
            self.wet.add(at, sound, gain * room, pan);
        }
    }

    fn pad(&mut self, bar: Bar, notes: &[f32], voicing: Voicing, gain: f32) {
        let mut layer = Mix::new(self.beat * 4.0 + voicing.release + 0.1);
        play::pad(&mut layer, 0.0, notes, self.beat * 4.0, voicing, gain);
        self.dry.add(bar.at, &layer.left, 0.71, -1.0);
        self.dry.add(bar.at, &layer.right, 0.71, 1.0);
        self.wet.add(bar.at, &layer.left, 0.4, -1.0);
        self.wet.add(bar.at, &layer.right, 0.4, 1.0);
    }

    /// The notes of the melody in this bar: time, length in seconds, note.
    fn melody(&self, bar: Bar, octave: i32) -> Vec<(f32, f32, f32)> {
        let half = (bar.index % 2) as f32 * 4.0;
        // the last bar of a phrase answers a step higher
        let lift = if bar.index % 8 >= 6 { 1 } else { 0 };
        self.motif
            .iter()
            .filter(|(at, _, _)| (half..half + 4.0).contains(at))
            .map(|&(at, length, step)| {
                let mut note = self.note(bar.degree % 7 + step + lift, octave);
                while note > 86.0 {
                    note -= 12.0;
                }
                (bar.at + (at - half) * self.beat, length * self.beat, note)
            })
            .collect()
    }

    fn play(&mut self, bar: Bar) {
        match self.tune.style {
            Style::Piano => self.piano(bar),
            Style::Ambient => self.ambient(bar),
            Style::Lofi => self.lofi(bar),
            Style::Acoustic => self.acoustic(bar),
            Style::Dance => self.dance(bar),
            Style::Trap => self.trap(bar),
            Style::Cinematic => self.cinematic(bar),
            Style::Retro => self.retro(bar),
            Style::Inspiring => self.inspiring(bar),
        }
    }

    fn piano(&mut self, bar: Bar) {
        let chord = self.chord(bar.degree, 3);
        let root = self.root(bar.degree);
        let low = play::piano(root + 12.0, self.beat * 3.8, 0.55);
        self.put(bar.at, &low, 0.5, (-0.2, 0.5));
        for i in 0..8usize {
            let note = chord[[0, 1, 2, 1, 0, 2, 1, 2][i]] + if i == 5 { 12.0 } else { 0.0 };
            let strength = if i % 4 == 0 { 0.5 } else { 0.38 } + self.rng.range(-0.04, 0.04);
            let sound = play::piano(note, self.beat * 1.4, strength);
            let late = self.rng.range(0.0, 0.012);
            self.put(bar.at + i as f32 * self.beat / 2.0 + late, &sound, 0.42, (0.05 * i as f32 - 0.15, 0.6));
        }
        if bar.level >= 1 {
            self.pad(bar, &chord, Voicing { attack: 0.9, release: 1.0, cutoff: 1100.0 }, 0.3);
        }
        if bar.level >= 2 {
            for (at, length, note) in self.melody(bar, 1) {
                let sound = play::piano(note, length, 0.75);
                self.put(at, &sound, 0.55, (0.15, 0.7));
            }
        }
    }

    fn ambient(&mut self, bar: Bar) {
        let mut notes = self.chord(bar.degree, 4);
        notes.push(self.root(bar.degree) + 12.0);
        self.pad(bar, &notes, Voicing { attack: 1.6, release: 2.4, cutoff: 750.0 + 350.0 * f32::from(bar.level) }, 0.55);
        let deep = play::bass(self.root(bar.degree), self.beat * 3.6, 0.5);
        if bar.level >= 1 {
            self.put(bar.at, &deep, 0.35, (0.0, 0.1));
        }
        for i in 0..8 {
            if self.rng.chance(0.18 + 0.1 * f32::from(bar.level)) {
                let step = [0, 1, 2, 4, 5][self.rng.below(5)];
                let sound = play::bell(self.note(step, 1), 3.0, 0.4);
                let pan = self.rng.range(-0.7, 0.7);
                self.put(bar.at + i as f32 * self.beat / 2.0, &sound, 0.2, (pan, 1.2));
            }
        }
    }

    fn lofi(&mut self, bar: Bar) {
        let chord = self.chord(bar.degree, 4);
        let swing = self.beat * 0.09;
        for (beat, length, strength) in [(0.0, 1.6, 0.6), (1.5, 0.4, 0.4), (2.5, 1.3, 0.5)] {
            let late = if beat % 1.0 > 0.0 { swing } else { 0.0 };
            for (i, note) in chord.iter().enumerate() {
                let sound = play::electric_piano(*note, length * self.beat, strength);
                self.put(bar.at + beat * self.beat + late + i as f32 * 0.008, &sound, 0.2, (0.15 * i as f32 - 0.2, 0.35));
            }
        }
        if bar.level >= 1 {
            let root = self.root(bar.degree);
            for (beat, length, up) in [(0.0, 1.4, 0.0), (1.75, 0.3, 0.0), (2.5, 1.0, 7.0)] {
                let sound = play::bass(root + up, length * self.beat, 0.8);
                self.put(bar.at + beat * self.beat, &sound, 0.42, (0.0, 0.0));
            }
            self.drums(bar, &[0.0, 1.75, 2.5], &[1.0, 3.0], swing);
        }
        if bar.level >= 2 {
            for (at, length, note) in self.melody(bar, 1) {
                let sound = play::electric_piano(note, length, 0.7);
                self.put(at + 0.01, &sound, 0.22, (0.25, 0.7));
            }
        }
    }

    /// A soft beat with hats on the eighths, the off-beats late by `swing`.
    fn drums(&mut self, bar: Bar, kicks: &[f32], snares: &[f32], swing: f32) {
        for beat in kicks {
            self.put(bar.at + beat * self.beat, &play::kick(0.7), 0.62, (0.0, 0.0));
        }
        for beat in snares {
            self.put(bar.at + beat * self.beat, &play::snare(185.0, 0.07), 0.34, (0.0, 0.25));
        }
        for i in 0..8 {
            let late = if i % 2 == 1 { swing } else { 0.0 };
            let gain = if i % 2 == 0 { 0.2 } else { 0.12 } * self.rng.range(0.8, 1.1);
            self.put(bar.at + i as f32 * self.beat / 2.0 + late, &play::hat(0.025), gain, (0.3, 0.05));
        }
    }

    fn acoustic(&mut self, bar: Bar) {
        let chord = self.chord(bar.degree, 3);
        let root = self.root(bar.degree) + 12.0;
        let notes = [root, chord[0], chord[1], chord[2], chord[1], chord[2], chord[0] + 12.0, chord[1]];
        for (i, note) in notes.into_iter().enumerate() {
            let seed = (bar.index * 8 + i) as u32;
            let sound = play::plucked(note, self.beat * 1.7, 0.45, seed);
            let late = self.rng.range(0.0, 0.008);
            self.put(bar.at + i as f32 * self.beat / 2.0 + late, &sound, if i % 4 == 0 { 0.5 } else { 0.38 }, (if i % 2 == 0 { -0.35 } else { 0.1 }, 0.35));
        }
        if bar.level >= 1 {
            for beat in [0.0, 2.0] {
                self.put(bar.at + beat * self.beat, &play::kick(0.45), 0.45, (0.0, 0.05));
                let low = play::bass(root - 12.0, self.beat * 1.7, 0.7);
                self.put(bar.at + beat * self.beat, &low, 0.33, (0.0, 0.0));
            }
            for i in 0..16 {
                self.put(bar.at + i as f32 * self.beat / 4.0, &play::shaker(), if i % 4 == 2 { 0.24 } else { 0.12 }, (0.4, 0.1));
            }
        }
        if bar.level >= 2 {
            for beat in [1.0, 3.0] {
                self.put(bar.at + beat * self.beat, &play::clap(), 0.24, (0.0, 0.3));
            }
            for (at, _, note) in self.melody(bar, 1) {
                let sound = play::bell(note, 1.4, 0.45);
                self.put(at, &sound, 0.24, (0.3, 0.6));
            }
        }
    }

    fn dance(&mut self, bar: Bar) {
        let chord = self.chord(bar.degree, 3);
        let root = self.root(bar.degree);
        let held = Voicing { attack: 0.05, release: 0.2, cutoff: [700.0, 1300.0, 2300.0][usize::from(bar.level)] };
        self.pad(bar, &chord, held, 0.3);
        if bar.level >= 1 {
            for i in 0..4 {
                let at = bar.at + i as f32 * self.beat;
                self.put(at, &play::kick(1.0), 0.8, (0.0, 0.0));
                self.put(at + self.beat / 2.0, &play::hat(0.05), 0.26, (0.2, 0.1));
                let low = play::synth_bass(root, self.beat * 0.4, 0.9);
                self.put(at + self.beat / 2.0, &low, 0.5, (0.0, 0.0));
            }
        }
        if bar.level >= 2 {
            for beat in [1.0, 3.0] {
                self.put(bar.at + beat * self.beat, &play::clap(), 0.36, (0.0, 0.35));
            }
            for beat in [0.0, 0.75, 1.5, 2.5, 3.25] {
                for note in &chord {
                    let sound = play::synth_pluck(note + 12.0, self.beat * 0.3, 0.7);
                    self.put(bar.at + beat * self.beat, &sound, 0.2, (0.0, 0.4));
                }
            }
            for (at, length, note) in self.melody(bar, 1) {
                let sound = play::synth_pluck(note, length * 0.8, 0.95);
                self.put(at, &sound, 0.34, (0.1, 0.6));
            }
        }
    }

    fn trap(&mut self, bar: Bar) {
        let chord = self.chord(bar.degree, 3);
        self.pad(bar, &chord, Voicing { attack: 0.4, release: 0.8, cutoff: 650.0 }, 0.32);
        for (i, step) in [0usize, 1, 2, 1].into_iter().enumerate() {
            let sound = play::bell(chord[step] + 12.0, 1.6, 0.55);
            self.put(bar.at + i as f32 * self.beat, &sound, 0.22, (0.2 - 0.13 * i as f32, 0.8));
        }
        if bar.level >= 1 {
            let root = self.root(bar.degree);
            for (beat, length) in [(0.0, 1.3), (1.5, 0.9), (2.75, 1.1)] {
                let sound = play::deep_bass(root, length * self.beat, 0.9);
                self.put(bar.at + beat * self.beat, &sound, 0.5, (0.0, 0.0));
                self.put(bar.at + beat * self.beat, &play::kick(1.0), 0.5, (0.0, 0.0));
            }
            self.put(bar.at + 2.0 * self.beat, &play::snare(200.0, 0.1), 0.42, (0.0, 0.35));
            self.put(bar.at + 2.0 * self.beat, &play::clap(), 0.3, (0.0, 0.3));
            self.rolling_hats(bar);
        }
        if bar.level >= 2 {
            for (at, length, note) in self.melody(bar, 1) {
                let sound = play::plucked(note, length, 0.2, note as u32);
                self.put(at, &sound, 0.3, (-0.25, 0.8));
            }
        }
    }

    /// Eighths that now and then break into a fast roll.
    fn rolling_hats(&mut self, bar: Bar) {
        for i in 0..8 {
            let at = bar.at + i as f32 * self.beat / 2.0;
            let hits = if i > 2 && self.rng.chance(0.25) { [3, 4, 6][self.rng.below(3)] } else { 1 };
            for hit in 0..hits {
                let gain = 0.2 + 0.08 * hit as f32 / hits as f32;
                self.put(at + hit as f32 * self.beat / 2.0 / hits as f32, &play::hat(0.018), gain, (-0.2, 0.05));
            }
        }
    }

    fn cinematic(&mut self, bar: Bar) {
        // this style grows from the first bar to the last
        let grown = (bar.index as f32 + 1.0) / self.bars as f32;
        let chord = self.chord(bar.degree, 3);
        let root = self.root(bar.degree);
        let mut notes = chord.clone();
        notes.push(root + 12.0);
        self.pad(bar, &notes, Voicing { attack: 0.5, release: 0.9, cutoff: 600.0 + 2200.0 * grown }, 0.3 + 0.3 * grown);
        for i in 0..16usize {
            let accent = if i % 4 == 0 { 0.95 } else { 0.55 };
            let note = [chord[0], chord[0], chord[1], chord[0], chord[2], chord[0], chord[1], chord[0]][i % 8] - 12.0;
            let sound = play::short_strings(note, accent * (0.4 + 0.6 * grown));
            self.put(bar.at + i as f32 * self.beat / 4.0, &sound, 0.55, (-0.3, 0.5));
            if bar.level >= 2 {
                let high = play::short_strings(note + 12.0, accent * 0.7);
                self.put(bar.at + i as f32 * self.beat / 4.0, &high, 0.4, (0.35, 0.5));
            }
        }
        if bar.level >= 1 {
            let hits: &[f32] = if bar.index.is_multiple_of(2) { &[0.0, 2.5] } else { &[0.0, 1.5, 2.5, 3.0, 3.5] };
            for beat in hits {
                self.put(bar.at + beat * self.beat, &play::big_drum(0.5 + 0.4 * grown), 0.75, (0.0, 0.5));
            }
        }
        if bar.level >= 2 {
            for (at, length, note) in self.melody(bar, 1) {
                let mut layer = Mix::new(length + 0.6);
                play::pad(&mut layer, 0.0, &[note, note - 12.0], length, Voicing { attack: 0.08, release: 0.4, cutoff: 2800.0 }, 0.6);
                self.put(at, &layer.left, 0.5, (0.1, 0.9));
            }
        }
    }

    fn retro(&mut self, bar: Bar) {
        let chord = self.chord(bar.degree, 3);
        let root = self.root(bar.degree);
        self.pad(bar, &chord, Voicing { attack: 0.2, release: 0.6, cutoff: 1500.0 }, 0.42);
        for i in 0..8 {
            if bar.level == 0 && i % 2 == 1 {
                continue;
            }
            let sound = play::synth_bass(root + if i % 4 == 3 { 12.0 } else { 0.0 }, self.beat * 0.42, 0.7);
            self.put(bar.at + i as f32 * self.beat / 2.0, &sound, 0.42, (0.0, 0.0));
        }
        if bar.level >= 1 {
            for beat in [0.0, 2.0] {
                self.put(bar.at + beat * self.beat, &play::kick(0.9), 0.75, (0.0, 0.0));
            }
            for beat in [1.0, 3.0] {
                self.put(bar.at + beat * self.beat, &play::snare(170.0, 0.13), 0.45, (0.0, 0.7));
            }
            for i in 0..8 {
                self.put(bar.at + i as f32 * self.beat / 2.0, &play::hat(0.03), 0.16, (0.3, 0.05));
            }
            for i in 0..16usize {
                let note = chord[[0, 1, 2, 1][i % 4]] + if i % 8 >= 4 { 24.0 } else { 12.0 };
                let sound = play::synth_pluck(note, self.beat * 0.2, 0.55);
                self.put(bar.at + i as f32 * self.beat / 4.0, &sound, 0.16, (if i % 2 == 0 { -0.6 } else { 0.6 }, 0.5));
            }
        }
        if bar.level >= 2 {
            for (at, length, note) in self.melody(bar, 1) {
                let sound = play::lead(note, length, 0.8);
                self.put(at, &sound, 0.3, (0.0, 0.7));
            }
        }
    }

    fn inspiring(&mut self, bar: Bar) {
        let chord = self.chord(bar.degree, 3);
        let root = self.root(bar.degree);
        for i in 0..8usize {
            let sound = play::plucked(chord[[0, 2, 1, 2][i % 4]] + 12.0, self.beat * 0.35, 0.65, (bar.index * 8 + i) as u32);
            self.put(bar.at + i as f32 * self.beat / 2.0, &sound, 0.34, (if i % 2 == 0 { -0.5 } else { 0.5 }, 0.5));
        }
        for note in &chord {
            let sound = play::piano(*note, self.beat * 3.6, 0.55);
            self.put(bar.at, &sound, 0.3, (0.0, 0.5));
        }
        if bar.level >= 1 {
            self.pad(bar, &chord, Voicing { attack: 0.5, release: 0.8, cutoff: 1500.0 }, 0.34);
            for i in 0..4 {
                let at = bar.at + i as f32 * self.beat;
                self.put(at, &play::kick(0.6), 0.5, (0.0, 0.0));
                let low = play::bass(root, self.beat * 0.85, 0.75);
                self.put(at, &low, 0.32, (0.0, 0.0));
            }
        }
        if bar.level >= 2 {
            for beat in [1.0, 3.0] {
                self.put(bar.at + beat * self.beat, &play::clap(), 0.3, (0.0, 0.4));
            }
            for i in 0..8 {
                self.put(bar.at + (i as f32 + 0.5) * self.beat / 2.0, &play::shaker(), 0.18, (0.3, 0.1));
            }
            for (at, length, note) in self.melody(bar, 1) {
                let sound = play::piano(note, length, 0.85);
                self.put(at, &sound, 0.42, (0.1, 0.6));
            }
        }
    }

    /// A rush of air into a fuller part, and a cymbal on its first beat, for the styles that carry it.
    fn transition(&mut self, bar: Bar) {
        if !matches!(self.tune.style, Style::Dance | Style::Trap | Style::Cinematic | Style::Retro | Style::Inspiring) {
            return;
        }
        let next = intensity(bar.index + 1, self.bars);
        if next == 2 && bar.level < 2 {
            let long = self.beat * 4.0;
            self.put(bar.at, &play::sweep_up(long), 0.35, (0.0, 0.3));
            self.put(bar.at + long, &play::crash(), 0.32, (0.2, 0.4));
        }
    }

    /// The home chord, left to ring.
    fn ending(&mut self, at: f32) {
        let chord = self.chord(self.tune.chords[0], 3);
        let root = self.root(self.tune.chords[0]) + 12.0;
        for (i, note) in chord.iter().chain([&root]).enumerate() {
            let sound = match self.tune.style {
                Style::Lofi => play::electric_piano(*note, 2.2, 0.55),
                Style::Acoustic => play::plucked(*note, 2.4, 0.45, i as u32),
                Style::Piano | Style::Inspiring => play::piano(*note, 2.3, 0.55),
                _ => play::bell(*note, 2.8, 0.45),
            };
            self.put(at + i as f32 * 0.02, &sound, 0.35, (0.2 * i as f32 - 0.3, 0.6));
        }
    }

    fn master(mut self) -> Mix {
        let (size, amount, pump, top) = match self.tune.style {
            Style::Ambient => (0.95, 0.9, 0.0, 15_000.0),
            Style::Piano => (0.75, 0.55, 0.0, 15_000.0),
            Style::Cinematic => (0.85, 0.6, 0.0, 16_000.0),
            Style::Lofi => (0.3, 0.35, 0.15, 6_500.0),
            Style::Dance => (0.5, 0.4, 0.55, 18_000.0),
            Style::Retro => (0.6, 0.45, 0.25, 15_000.0),
            Style::Acoustic | Style::Trap | Style::Inspiring => (0.5, 0.45, 0.0, 17_000.0),
        };
        if !matches!(self.tune.style, Style::Acoustic) {
            self.wet.echo(self.beat * 0.75, 0.35, 0.45);
        }
        let room = self.wet.room(size);
        let mut out = self.dry;
        out.over(&room, amount);
        if pump > 0.0 {
            let (beat, bars) = (self.beat, self.bars);
            // the music dips on every beat of the drums, the pull of dance music
            out.shape(|t, x| {
                let level = intensity((t / (beat * 4.0)) as usize, bars);
                let x = if level == 0 { x } else { x * (1.0 - pump * (-(t % beat) / (beat * 0.22)).exp()) };
                (x * 1.1).tanh()
            });
            if matches!(self.tune.style, Style::Dance) {
                // the drum itself does not dip
                for bar in (0..bars).filter(|bar| intensity(*bar, bars) > 0) {
                    for i in 0..4 {
                        out.add((bar as f32 * 4.0 + i as f32) * beat, &play::kick(1.0), 0.4, 0.0);
                    }
                }
            }
        }
        if matches!(self.tune.style, Style::Lofi) {
            let mut dust = Rng::new(3);
            for i in 0..out.len() {
                let speck = if dust.chance(0.00025) { dust.noise() * 0.12 } else { 0.0 } + dust.noise() * 0.0025;
                out.left[i] += speck;
                out.right[i] += speck;
            }
        }
        let (low, high) = match self.tune.style {
            Style::Piano | Style::Acoustic => (0.8, 1.0),
            Style::Ambient => (1.0, 2.0),
            Style::Lofi => (0.7, 1.5),
            Style::Inspiring => (0.65, 1.8),
            Style::Retro => (0.8, 2.6),
            Style::Dance | Style::Cinematic => (0.6, 3.2),
            Style::Trap => (0.65, 3.6),
        };
        out.tone(low, high);
        out.low_pass(top);
        out.high_pass(28.0);
        let n = out.len();
        let fade = samples(1.2) as f32;
        for channel in [&mut out.left, &mut out.right] {
            for (i, x) in channel.iter_mut().enumerate().skip(n.saturating_sub(fade as usize)) {
                *x *= (n - i) as f32 / fade;
            }
        }
        out.finish(0.14)
    }
}
