//! YeluFilm's own effects (Effects panel ▸ YeluFilm ▸ Time & Glitch): Speed Ramp, Slow Shutter and
//! Digital Glitch, and the timing of a speed ramp.
//!
//! A Speed Ramp keeps the clip's length and its first and last picture: it only divides the time
//! between them differently, so nothing on the timeline moves and linked audio stays in step at
//! both ends. The pixels of the other two live in `filmcraft_render::vfx::yelu`.

mod looks;

use filmcraft_time::Tick;

use super::{EffectDef, EffectInstance, Param, ParamDef, ParamValue, b, ch, f, fs, video};
use crate::track::TrackItem;

/// Effects panel folder of our own effects.
pub const YELU_EFFECTS: &[&str] = &["YeluFilm", "Time & Glitch"];
/// Effects panel folder (top level) of everything of our own.
pub const YELU_TOP: &str = "YeluFilm";

pub const RAMP: &str = "speed_ramp";
/// The media range (seconds) a ramp was laid out over, kept by both pieces when its clip is cut.
/// Not parameters: they have no row in Effect Controls.
const RANGE: [&str; 2] = ["range_in", "range_out"];

fn still(mut p: ParamDef) -> ParamDef {
    p.animatable = false;
    p
}

pub(super) fn defs() -> Vec<EffectDef> {
    let mut v = vec![
        video(
            RAMP,
            "Speed Ramp",
            YELU_EFFECTS,
            vec![
                ch("shape", "Ramp", &["Fast – Slow – Fast", "Slow – Fast – Slow", "Fast to Slow", "Slow to Fast", "On the Beat"], 0),
                still(f("slow", "Slow Speed", 30.0, 5.0, 100.0, "%")),
                still(f("position", "Moment", 50.0, 0.0, 100.0, "%")),
                still(f("width", "Length", 45.0, 5.0, 90.0, "%")),
                still(f("smooth", "Smoothness", 50.0, 0.0, 100.0, "%")),
                still(fs("beats", "Beats", 4.0, (1.0, 64.0), (1.0, 16.0), "", 0)),
            ],
        ),
        video(
            "slow_shutter",
            "Slow Shutter",
            YELU_EFFECTS,
            vec![
                ch("style", "Style", &["Smear", "Light Trails", "Ghosts"], 0),
                fs("trail", "Trail Length (seconds)", 0.4, (0.0, 3.0), (0.0, 1.5), "", 2),
                f("strength", "Strength", 85.0, 0.0, 100.0, "%"),
                fs("rate", "Frame Rate", 12.0, (0.0, 60.0), (0.0, 30.0), "", 0),
            ],
        ),
        video(
            "digital_glitch",
            "Digital Glitch",
            YELU_EFFECTS,
            vec![
                f("amount", "Amount", 60.0, 0.0, 100.0, "%"),
                fs("bursts", "Bursts per Second", 1.5, (0.1, 20.0), (0.1, 6.0), "", 1),
                f("burst_length", "Burst Length", 40.0, 0.0, 100.0, "%"),
                fs("block_size", "Block Size", 70.0, (4.0, 1000.0), (4.0, 300.0), "", 0),
                f("split", "Color Split", 50.0, 0.0, 100.0, "%"),
                f("lines", "Scan Lines", 25.0, 0.0, 100.0, "%"),
                b("smooth_start", "Fade Bursts", false),
                fs("seed", "Random Seed", 0.0, (0.0, 10000.0), (0.0, 1000.0), "", 0),
            ],
        ),
    ];
    v.extend(looks::defs());
    v
}

fn step(edge: f64, soft: f64, x: f64) -> f64 {
    if soft < 1e-6 {
        return if x < edge { 0.0 } else { 1.0 };
    }
    let t = ((x - edge) / soft + 0.5).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A ramp's settings, read once per frame.
struct Ramp {
    shape: u32,
    slow: f64,
    position: f64,
    width: f64,
    smooth: f64,
    beats: f64,
}

impl Ramp {
    fn of(e: &EffectInstance) -> Self {
        let n = |id: &str| {
            let v = e.f64_at(id, Tick::ZERO);
            if v.is_finite() { v } else { 0.0 }
        };
        let shape = match e.param("shape").map(|p| &p.value) {
            Some(ParamValue::Choice(c)) => *c,
            _ => 0,
        };
        Self {
            shape,
            slow: (n("slow") / 100.0).clamp(0.05, 1.0),
            position: (n("position") / 100.0).clamp(0.0, 1.0),
            width: (n("width") / 100.0).clamp(0.05, 0.9),
            smooth: (n("smooth") / 100.0).clamp(0.0, 1.0),
            beats: n("beats").round().clamp(1.0, 64.0),
        }
    }
    /// How fast the clip runs at `u` (0..1 of it): 0 = the slow speed, 1 = the fast one.
    fn fast(&self, u: f64) -> f64 {
        let inside = || {
            let soft = self.smooth * self.width;
            step(self.position - self.width / 2.0, soft, u) * (1.0 - step(self.position + self.width / 2.0, soft, u))
        };
        // a ramp all the way to either end would have no fast part left to make up the time
        let turn = || step(self.position.clamp(0.1, 0.9), self.smooth * 0.8, u);
        match self.shape {
            1 => inside(),
            2 => 1.0 - turn(),
            3 => turn(),
            4 => (1.0 - (u * self.beats).fract()).powf(4.0 - 2.5 * self.smooth),
            _ => 1.0 - inside(),
        }
    }
    /// Where in the clip (0..1) the picture shown at `u` comes from.
    fn warp(&self, u: f64) -> f64 {
        // one fixed grid for every `u`, so time never runs backwards between two frames
        const CELLS: usize = 4096;
        let area = |to: f64| -> f64 {
            let at = to * CELLS as f64;
            let cell = |i: usize| self.fast((i as f64 + 0.5) / CELLS as f64);
            let whole = (at as usize).min(CELLS);
            let part = if whole < CELLS { cell(whole) * (at - whole as f64) } else { 0.0 };
            ((0..whole).map(cell).sum::<f64>() + part) / CELLS as f64
        };
        let total = area(1.0);
        if total < 1e-3 {
            return u;
        }
        // slow·u + (fast − slow)·∫g, with `fast` chosen so the whole clip is played
        (self.slow * u + (1.0 - self.slow) * area(u) / total).clamp(0.0, 1.0)
    }
}

impl TrackItem {
    /// The Speed Ramp in force: the last one switched on.
    pub fn speed_ramp(&self) -> Option<&EffectInstance> {
        if self.frame_hold.is_some() {
            return None;
        }
        self.effects.iter().rev().find(|e| e.enabled && e.effect == RAMP)
    }

    /// The media range a ramp runs over: the one it was laid out on before a cut, if this clip
    /// still shows part of it, else the clip's own.
    fn ramp_range(&self, e: &EffectInstance) -> (Tick, Tick) {
        let own = (self.source_in, self.source_out());
        let kept = |id: &str| e.params.get(id).and_then(|p| if let ParamValue::Float(v) = p.value { Some(Tick::from_seconds_f64(v)) } else { None });
        match (kept(RANGE[0]), kept(RANGE[1])) {
            (Some(a), Some(b)) if a < b && a < own.1 && own.0 < b => (a, b),
            _ => own,
        }
    }

    /// The timeline time whose picture this clip shows at `t`: `t` itself without a Speed Ramp.
    /// Only the picture moves; effects, keyframes and audio keep their own time.
    pub fn picture_time_at(&self, t: Tick) -> Tick {
        let Some(e) = self.speed_ramp() else { return t };
        let speed = self.speed.abs();
        let (a, b) = self.ramp_range(e);
        let len = (b - a).0 as f64;
        if len < 1.0 || speed < 1e-9 {
            return t;
        }
        let media =
            self.source_in.0 as f64 + if self.reverse { (self.duration - (t - self.start)).0 as f64 * speed } else { (t - self.start).0 as f64 * speed };
        let u = (media - a.0 as f64) / len;
        let u = if self.reverse { 1.0 - u } else { u };
        if !(0.0..1.0).contains(&u) {
            return t;
        }
        t + Tick(((Ramp::of(e).warp(u) - u) * len / speed).round() as i64)
    }

    /// The last media time a ramped clip may show (see [`Self::source_out`]).
    pub fn picture_out(&self) -> Tick {
        self.speed_ramp().map_or_else(|| self.source_out(), |e| self.source_out().max(self.ramp_range(e).1))
    }

    /// Before the clip is cut: keep its ramps over the media they run over now, so both pieces
    /// together still play the same.
    pub fn pin_speed_ramp(&mut self) {
        let ranges: Vec<_> = self.effects.iter().map(|e| (e.effect == RAMP).then(|| self.ramp_range(e))).collect();
        for (e, range) in self.effects.iter_mut().zip(ranges) {
            if let Some((a, b)) = range {
                for (id, v) in RANGE.into_iter().zip([a, b]) {
                    e.params.insert(id.into(), Param::new(ParamValue::Float(v.seconds())));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::find_effect;

    fn ramp(shape: u32) -> EffectInstance {
        let mut e = find_effect(RAMP).unwrap().instance();
        e.param_mut("shape").unwrap().value = ParamValue::Choice(shape);
        e
    }

    #[test]
    fn every_ramp_plays_the_whole_clip_forwards_and_slows_to_the_speed_asked_for() {
        for shape in 0..5 {
            for (position, width) in [(50.0, 45.0), (0.0, 5.0), (100.0, 90.0)] {
                let mut e = ramp(shape);
                e.param_mut("position").unwrap().value = ParamValue::Float(position);
                e.param_mut("width").unwrap().value = ParamValue::Float(width);
                let r = Ramp::of(&e);
                let at: Vec<f64> = (0..=200).map(|i| r.warp(i as f64 / 200.0)).collect();
                assert!(at[0].abs() < 1e-9 && (at[200] - 1.0).abs() < 1e-9, "shape {shape}: both ends stay");
                let slowest = at.windows(2).map(|w| (w[1] - w[0]) * 200.0).fold(f64::MAX, f64::min);
                assert!(slowest > 0.29, "shape {shape} at {position}/{width}: {slowest}");
            }
        }
        let r = Ramp::of(&ramp(0));
        let middle = (r.warp(0.51) - r.warp(0.49)) / 0.02;
        assert!((middle - 0.3).abs() < 0.01, "30 % in the slow part: {middle}");
    }
}
