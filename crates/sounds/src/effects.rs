//! The sound effects.

use std::f32::consts::TAU;

use crate::dsp::{Filter, Mix, Rng, SR, Saw, decay, envelope, fill, pitch, sine};
use crate::instruments as play;

/// How loud an effect that hits and one that lies under a scene are.
const FRONT: f32 = 0.2;
const BACK: f32 = 0.07;

/// The effect with this id.
pub(crate) fn render(id: &str) -> Option<Mix> {
    moves(id).or_else(|| hits(id)).or_else(|| screen(id)).or_else(|| nature(id)).or_else(|| fun(id))
}

/// Air that comes past: the filter opens until `top` and closes again, from one side to the other.
fn whoosh(seconds: f32, (low, high): (f32, f32), top: f32, seed: u32) -> Mix {
    let mut out = Mix::new(seconds);
    for side in [0u32, 1] {
        let mut rng = Rng::new(seed + side);
        let (mut one, mut two) = (Filter::default(), Filter::default());
        let sound = fill(seconds, |t| {
            let x = t / seconds;
            let rise = if x < top { x / top } else { 1.0 - (x - top) / (1.0 - top) };
            let shape = rise * rise * (3.0 - 2.0 * rise);
            let noise = rng.noise();
            let air = one.run(noise, low + (high - low) * shape, 1.8).band + 0.5 * two.run(noise, low * 0.6 + high * 0.3 * shape, 0.9).low;
            // it travels: left first, right last
            let travel = if side == 0 { 1.0 - 0.7 * x } else { 0.3 + 0.7 * x };
            air * shape * shape * travel
        });
        out.add(0.0, &sound, 0.7, if side == 0 { -1.0 } else { 1.0 });
    }
    out
}

fn moves(id: &str) -> Option<Mix> {
    let mix = match id {
        "whoosh-fast" => whoosh(0.45, (300.0, 5200.0), 0.45, 11),
        "whoosh-soft" => whoosh(0.9, (200.0, 2200.0), 0.5, 13),
        "whoosh-deep" => whoosh(1.4, (60.0, 750.0), 0.55, 17),
        "whoosh-long" => whoosh(2.2, (150.0, 3800.0), 0.7, 19),
        "swish" => whoosh(0.22, (1800.0, 9500.0), 0.4, 23),
        "riser-short" => riser(2.0),
        "riser-long" => riser(5.0),
        "fall" => fall(),
        "reverse" => reverse(),
        _ => return None,
    };
    Some(mix.finish(FRONT))
}

/// Tension that builds: noise and a tone that both climb.
fn riser(seconds: f32) -> Mix {
    let mut out = Mix::new(seconds);
    for (seed, pan) in [(31, -0.8), (37, 0.8)] {
        let mut rng = Rng::new(seed);
        let (mut filter, mut tone) = (Filter::default(), Filter::default());
        let (mut a, mut b) = (Saw::new(0.0), Saw::new(0.3));
        let sound = fill(seconds, |t| {
            let x = t / seconds;
            let f = 110.0 * 2f32.powf(2.6 * x * x);
            let saw = tone.run(a.next(f) + b.next(f * (1.004 + 0.01 * x)), 500.0 + 5500.0 * x * x, 1.0).low * 0.35;
            // the pulse quickens towards the end
            let pulse = 0.65 + 0.35 * sine(2.0 + 5.0 * x, t);
            (filter.run(rng.noise(), 300.0 + 8500.0 * x * x, 1.6).band * 0.7 + saw * pulse) * x.powf(1.7)
        });
        out.add(0.0, &sound, 0.8, pan);
    }
    out
}

fn fall() -> Mix {
    let mut phase = 0.0f32;
    let mut rng = Rng::new(41);
    let mut filter = Filter::default();
    let dry = Mix::mono(fill(2.4, |t| {
        phase = (phase + (38.0 + 520.0 * decay(t, 0.5)) / SR).fract();
        ((TAU * phase).sin() + filter.run(rng.noise(), 200.0 + 5000.0 * decay(t, 0.45), 1.0).low * 0.5) * envelope(t, 0.02, 1.2, 1.2)
    }));
    with_room(dry, 0.6, 0.4)
}

/// A cymbal played backwards.
fn reverse() -> Mix {
    let mut sound = play::crash();
    sound.reverse();
    Mix::mono(sound)
}

fn with_room(dry: Mix, size: f32, amount: f32) -> Mix {
    let room = dry.room(size);
    let mut out = dry;
    out.over(&room, amount);
    out
}

/// Puts a hit in front of enough silence for its room to die away.
fn in_room(sound: &[f32], seconds: f32, size: f32, amount: f32) -> Mix {
    let mut dry = Mix::new(seconds);
    dry.add(0.0, sound, 1.0, 0.0);
    let mut out = with_room(dry, size, amount);
    out.shape(|t, x| x * envelope(t, 0.0001, seconds * 0.6, seconds * 0.4));
    out
}

fn hits(id: &str) -> Option<Mix> {
    let mix = match id {
        "impact" => {
            // the crack on top is what a phone's small speaker plays of it
            let mut rng = Rng::new(47);
            let mut filter = Filter::default();
            let crack = fill(0.5, |t| filter.run(rng.noise(), 250.0 + 3800.0 * decay(t, 0.05), 0.7).low * decay(t, 0.09));
            let mut dry = Mix::new(3.0);
            dry.add(0.0, &play::big_drum(1.0), 1.0, 0.0);
            dry.add(0.0, &crack, 1.1, 0.0);
            with_room(dry, 0.85, 0.7)
        }
        "impact-metal" => {
            let ring: Vec<f32> = fill(2.2, |t| {
                [(211.0, 0.9), (347.0, 0.7), (523.0, 0.5), (811.0, 0.4), (1290.0, 0.25), (2117.0, 0.15)]
                    .iter()
                    .map(|(f, tau)| sine(*f, t) * decay(t, *tau))
                    .sum::<f32>()
                    * 0.3
            });
            let mut dry = Mix::new(3.4);
            dry.add(0.0, &play::big_drum(1.0), 0.9, 0.0);
            dry.add(0.0, &ring, 0.8, 0.0);
            with_room(dry, 0.85, 0.7)
        }
        "boom" => {
            let mut phase = 0.0f32;
            Mix::mono(fill(3.0, |t| {
                phase = (phase + (34.0 + 90.0 * decay(t, 0.2)) / SR).fract();
                ((TAU * phase).sin() * 4.0).tanh() * decay(t, 0.9) * envelope(t, 0.004, 2.0, 1.0)
            }))
        }
        "brass" => film_brass(),
        "drum-roll" => drum_roll(),
        "drum-hit" => in_room(&play::snare(190.0, 0.11), 1.0, 0.4, 0.5),
        "heartbeat" => heartbeat(),
        _ => return None,
    };
    Some(mix.finish(FRONT))
}

/// The low, loud brass of film trailers.
fn film_brass() -> Mix {
    let mut out = Mix::new(3.6);
    for (i, note) in [26.0, 38.0, 45.0, 50.0].into_iter().enumerate() {
        for pan in [-0.6, 0.6] {
            let (mut a, mut b, mut filter) = (Saw::new(0.1 * i as f32), Saw::new(0.6), Filter::default());
            let f = pitch(note) * if pan > 0.0 { 1.003 } else { 0.998 };
            let sound = fill(3.0, |t| {
                let x = filter.run(a.next(f) + b.next(f * 1.007), 180.0 + 1900.0 * envelope(t, 0.12, 0.5, 2.3), 0.9).low;
                (x * 1.6).tanh() * envelope(t, 0.05, 0.9, 2.1)
            });
            out.add(0.0, &sound, 0.3, pan);
        }
    }
    with_room(out, 0.8, 0.6)
}

fn drum_roll() -> Mix {
    let mut out = Mix::new(4.0);
    let mut rng = Rng::new(59);
    let (mut t, mut left) = (0.0, true);
    while t < 2.95 {
        let hit = play::snare(200.0, 0.05);
        out.add(t, &hit, (0.25 + 0.5 * t / 3.0) * rng.range(0.8, 1.1), if left { -0.2 } else { 0.2 });
        t += 0.042 + rng.range(0.0, 0.006);
        left = !left;
    }
    out.add(3.0, &play::snare(180.0, 0.14), 1.3, 0.0);
    out.add(3.0, &play::kick(1.0), 1.2, 0.0);
    out.add(3.0, &play::crash(), 0.8, 0.0);
    with_room(out, 0.4, 0.35)
}

fn heartbeat() -> Mix {
    let mut out = Mix::new(4.0);
    for beat in 0..4 {
        for (late, gain) in [(0.0, 1.0), (0.27, 0.7)] {
            let mut phase = 0.0f32;
            let thump = fill(0.3, |t| {
                phase = (phase + (42.0 + 30.0 * decay(t, 0.03)) / SR).fract();
                ((TAU * phase).sin() * 3.0).tanh() * decay(t, 0.07) * envelope(t, 0.004, 0.2, 0.1)
            });
            out.add(0.05 + beat as f32 * 0.95 + late, &thump, gain, 0.0);
        }
    }
    out
}

fn screen(id: &str) -> Option<Mix> {
    let mix = match id {
        "click" => Mix::mono(click(2600.0)),
        "mouse" => {
            let mut out = Mix::new(0.22);
            out.add(0.0, &click(2100.0), 1.0, 0.0);
            out.add(0.095, &click(2900.0), 0.6, 0.0);
            out
        }
        "typing" => typing(),
        "pop" => Mix::mono(bubble(380.0, 900.0, 0.09)),
        "bubble" => {
            let mut out = Mix::new(0.6);
            for (at, f) in [(0.0, 420.0), (0.11, 610.0), (0.2, 520.0), (0.31, 790.0)] {
                out.add(at, &bubble(f, f * 1.8, 0.1), 0.8, 0.0);
            }
            out
        }
        "ding" => in_room(&play::bell(88.0, 1.8, 0.5), 2.2, 0.5, 0.4),
        "message" => notes(&[(0.0, 79.0), (0.12, 84.0)], 0.9),
        "success" => notes(&[(0.0, 72.0), (0.1, 76.0), (0.2, 79.0), (0.32, 84.0)], 1.4),
        "wrong" => {
            let (mut a, mut b) = (Saw::new(0.0), Saw::new(0.0));
            Mix::mono(fill(0.75, |t| {
                (a.next(110.0) + b.next(116.5)) * 0.4 * (envelope(t, 0.005, 0.2, 0.05) + if t > 0.32 { envelope(t - 0.32, 0.005, 0.3, 0.08) } else { 0.0 })
            }))
        }
        "coin" => notes(&[(0.0, 83.0), (0.075, 88.0)], 1.0),
        "camera" => shutter(),
        "glitch" => glitch(0.7, 73),
        "glitch-long" => glitch(1.6, 79),
        "static" => {
            let mut rng = Rng::new(83);
            let mut filter = Filter::default();
            Mix::mono(fill(1.0, |t| filter.run(rng.noise(), 3000.0, 0.6).band * if (t * 23.0).fract() < 0.85 { 1.0 } else { 0.25 }))
        }
        "censor" => Mix::mono(fill(1.0, |t| sine(1000.0, t) * envelope(t, 0.004, 0.985, 0.01))),
        "countdown" => {
            let mut out = Mix::new(3.8);
            for i in 0..4 {
                let long = if i == 3 { 0.6 } else { 0.12 };
                let f = if i == 3 { 1320.0 } else { 660.0 };
                out.add(i as f32, &fill(long + 0.05, |t| sine(f, t) * envelope(t, 0.004, long, 0.05)), 1.0, 0.0);
            }
            out
        }
        "tape-stop" => tape_stop(),
        _ => return None,
    };
    Some(mix.finish(FRONT))
}

fn click(f: f32) -> Vec<f32> {
    let mut rng = Rng::new(f as u32);
    let mut filter = Filter::default();
    fill(0.09, |t| filter.run(rng.noise(), f, 3.0).band * decay(t, 0.004) + sine(f * 0.5, t) * decay(t, 0.006) * 0.4)
}

fn bubble(from: f32, to: f32, seconds: f32) -> Vec<f32> {
    let mut phase = 0.0f32;
    fill(seconds, |t| {
        phase = (phase + (from + (to - from) * t / seconds) / SR).fract();
        (TAU * phase).sin() * envelope(t, 0.004, seconds * 0.3, seconds * 0.7)
    })
}

/// A few bells, each at its time.
fn notes(list: &[(f32, f32)], seconds: f32) -> Mix {
    let mut dry = Mix::new(seconds + 0.3);
    for (at, note) in list {
        dry.add(*at, &play::bell(*note, seconds, 0.45), 0.6, 0.0);
    }
    with_room(dry, 0.3, 0.3)
}

fn typing() -> Mix {
    let mut out = Mix::new(3.0);
    let mut rng = Rng::new(97);
    let mut t = 0.03;
    while t < 2.85 {
        let key = click(rng.range(1300.0, 2300.0));
        out.add(t, &key, rng.range(0.5, 1.0), rng.range(-0.4, 0.4));
        t += if rng.chance(0.12) { rng.range(0.22, 0.38) } else { rng.range(0.07, 0.16) };
    }
    with_room(out, 0.1, 0.25)
}

fn shutter() -> Mix {
    let mut out = Mix::new(0.4);
    let mut rng = Rng::new(101);
    let mut filter = Filter::default();
    let curtain = fill(0.07, |t| filter.run(rng.noise(), 3600.0, 0.8).band * envelope(t, 0.004, 0.03, 0.04));
    for (at, gain) in [(0.0, 1.0), (0.13, 0.85)] {
        out.add(at, &click(1700.0), gain, 0.0);
        out.add(at + 0.006, &curtain, gain * 0.7, 0.1);
    }
    with_room(out, 0.1, 0.2)
}

/// Short, crushed bits of tone and noise with gaps between them.
fn glitch(seconds: f32, seed: u32) -> Mix {
    let mut out = Mix::new(seconds);
    let mut rng = Rng::new(seed);
    let mut t = 0.0;
    while t < seconds - 0.08 {
        let long = rng.range(0.02, 0.09);
        let f = [90.0, 180.0, 740.0, 1480.0, 3100.0][rng.below(5)];
        let noisy = rng.chance(0.4);
        let hold = [6usize, 14, 28, 50][rng.below(4)];
        let (mut kept, mut n) = (0.0, 0usize);
        let mut local = rng.clone();
        let bit = fill(long, |t| {
            if n.is_multiple_of(hold) {
                kept = if noisy { local.noise() } else { sine(f, t).signum() * 0.7 };
            }
            n += 1;
            kept
        });
        let pan = rng.range(-0.8, 0.8);
        out.add(t, &bit, 0.6, pan);
        t += long + if rng.chance(0.4) { rng.range(0.01, 0.06) } else { 0.0 };
    }
    out
}

/// A chord on a tape that is switched off.
fn tape_stop() -> Mix {
    let (mut phase, seconds) = (0.0f32, 1.3);
    Mix::mono(fill(seconds, |t| {
        let speed = (1.0 - t / seconds).powf(0.8);
        phase += speed / SR;
        [220.0, 277.2, 329.6].iter().map(|f| sine(*f, phase) + 0.4 * sine(f * 2.0, phase) + 0.2 * sine(f * 3.0, phase)).sum::<f32>() * 0.3 * speed.powf(0.4)
    }))
}

/// Noise for both sides that `shape` colours: gets the noise, its filter, the time and the side.
fn weather(seconds: f32, seed: u32, shape: impl Fn(f32, &mut Filter, f32, f32) -> f32) -> Mix {
    let mut channels = [0u32, 1].map(|side| {
        let mut rng = Rng::new(seed + side * 7);
        let mut filter = Filter::default();
        fill(seconds, |t| shape(rng.noise(), &mut filter, t, side as f32))
    });
    let right = std::mem::take(&mut channels[1]);
    let left = std::mem::take(&mut channels[0]);
    let mut out = Mix { left, right };
    out.shape(|t, x| x * envelope(t, 0.5, seconds - 0.8, 0.8));
    out
}

fn nature(id: &str) -> Option<Mix> {
    let mix = match id {
        "rain" => {
            let mut out = weather(15.0, 103, |x, f, _, _| f.run(x, 4200.0, 0.5).band * 0.5 + x * 0.08);
            let mut rng = Rng::new(107);
            for _ in 0..900 {
                let drop = bubble(rng.range(1500.0, 5200.0), 900.0, 0.012);
                out.add(rng.range(0.3, 14.3), &drop, rng.range(0.02, 0.16), rng.range(-1.0, 1.0));
            }
            out
        }
        "wind" => weather(15.0, 109, |x, f, t, side| {
            let gust = 0.5 + 0.3 * sine(0.11, t + side) + 0.2 * sine(0.27, t + 2.0 * side);
            f.run(x, 180.0 + 650.0 * gust, 2.2).band * (0.3 + 0.7 * gust)
        }),
        "sea" => weather(18.0, 113, |x, f, t, side| {
            let wave = (0.5 + 0.5 * sine(1.0 / 7.5, t + 0.4 * side - 1.9)).powi(3);
            f.run(x, 350.0 + 2600.0 * wave, 0.6).low * (0.18 + 0.82 * wave)
        }),
        "fire" => {
            let mut out = weather(12.0, 127, |x, f, t, _| f.run(x, 260.0, 0.7).low * (0.5 + 0.1 * sine(0.9, t)));
            let mut rng = Rng::new(131);
            for _ in 0..170 {
                let snap = click(rng.range(900.0, 4200.0));
                out.add(rng.range(0.2, 11.4), &snap, rng.range(0.05, 0.6).powi(2), rng.range(-0.7, 0.7));
            }
            out
        }
        "thunder" => {
            let out = weather(7.0, 137, |x, f, t, side| {
                let roll: f32 =
                    [(0.0, 1.0), (0.7, 0.6), (1.5, 0.7), (2.9, 0.4)].iter().filter(|(at, _)| t >= *at).map(|(at, gain)| gain * decay(t - at, 0.7)).sum();
                f.run(x, 90.0 + 900.0 * decay(t, 0.25) + 20.0 * side, 0.7).low * roll
            });
            with_room(out, 0.9, 0.6)
        }
        "night" => {
            let mut out = weather(12.0, 139, |x, f, _, _| f.run(x, 500.0, 0.6).low * 0.05);
            for (f, at, pan) in [(4300.0, 0.4, -0.7), (4650.0, 0.9, 0.6), (3900.0, 0.2, 0.1)] {
                let chirp = fill(11.0, |t| {
                    let on = ((t + at) * 1.35).fract() < 0.42;
                    if on { sine(f, t) * (0.5 + 0.5 * sine(38.0, t)).powi(2) * 0.12 } else { 0.0 }
                });
                out.add(0.2, &chirp, 0.4, pan);
            }
            out
        }
        "vinyl" => {
            let mut out = weather(12.0, 149, |x, f, _, _| f.run(x, 1200.0, 0.5).low * 0.06);
            let mut rng = Rng::new(151);
            for _ in 0..260 {
                out.add(rng.range(0.1, 11.6), &click(rng.range(1500.0, 5000.0)), rng.range(0.04, 0.3), rng.range(-0.5, 0.5));
            }
            out
        }
        _ => return None,
    };
    Some(mix.finish(if id == "thunder" { FRONT } else { BACK }))
}

fn fun(id: &str) -> Option<Mix> {
    let mix = match id {
        "boing" => {
            let mut phase = 0.0f32;
            Mix::mono(fill(1.1, |t| {
                phase = (phase + (170.0 + 130.0 * t + 90.0 * decay(t, 0.4) * sine(11.0, t)) / SR).fract();
                ((TAU * phase).sin() + 0.4 * (TAU * 2.0 * phase).sin()) * decay(t, 0.4) * envelope(t, 0.004, 0.8, 0.3)
            }))
        }
        "slide-up" => slide(420.0, 1500.0),
        "slide-down" => slide(1500.0, 380.0),
        "laser" => {
            let mut phase = 0.0f32;
            Mix::mono(fill(0.4, |t| {
                phase = (phase + (180.0 + 3200.0 * decay(t, 0.07)) / SR).fract();
                ((TAU * phase).sin() * 2.0).tanh() * decay(t, 0.13)
            }))
        }
        "clock" => {
            let mut out = Mix::new(6.0);
            for i in 0..6 {
                out.add(i as f32, &click(if i % 2 == 0 { 3100.0 } else { 2300.0 }), 1.0, 0.0);
            }
            with_room(out, 0.2, 0.4)
        }
        "alarm" => Mix::mono(fill(2.0, |t| {
            let on = (t * 4.0).fract() < 0.55 && (t % 1.0) < 0.75;
            if on { (sine(2050.0, t) * 1.6).tanh() * 0.5 } else { 0.0 }
        })),
        "phone" => {
            let mut hum = Saw::new(0.0);
            let mut filter = Filter::default();
            Mix::mono(fill(2.0, |t| {
                let on = envelope(t, 0.03, 0.55, 0.05) + if t > 1.0 { envelope(t - 1.0, 0.03, 0.55, 0.05) } else { 0.0 };
                filter.run(hum.next(155.0), 900.0, 1.5).band * on
            }))
        }
        "applause" => applause(),
        _ => return None,
    };
    Some(mix.finish(FRONT))
}

fn slide(from: f32, to: f32) -> Mix {
    let mut phase = 0.0f32;
    let mut rng = Rng::new(157);
    let mut breath = Filter::default();
    Mix::mono(fill(0.8, |t| {
        let f = from * (to / from).powf((t / 0.7).min(1.0)) * (1.0 + 0.012 * sine(6.5, t));
        phase = (phase + f / SR).fract();
        ((TAU * phase).sin() + breath.run(rng.noise(), f, 6.0).band * 0.25) * envelope(t, 0.03, 0.65, 0.15)
    }))
}

/// A room full of people clapping, each at a pace of their own.
fn applause() -> Mix {
    let mut out = Mix::new(5.5);
    let mut rng = Rng::new(163);
    for person in 0..70u32 {
        let (tone, pan, pace) = (rng.range(800.0, 2200.0), rng.range(-1.0, 1.0), rng.range(0.19, 0.3));
        let (gain, stops) = (rng.range(0.15, 0.6), rng.range(3.4, 5.0));
        let mut noise = Rng::new(1000 + person);
        let mut filter = Filter::default();
        let hands = fill(0.05, |t| filter.run(noise.noise(), tone, 1.6).band * decay(t, 0.009));
        let mut t = rng.range(0.0, 0.7);
        while t < stops {
            out.add(t, &hands, gain * rng.range(0.6, 1.0) * envelope(t, 0.5, 3.2, 2.0), pan);
            t += pace * rng.range(0.9, 1.1);
        }
    }
    with_room(out, 0.5, 0.6)
}
