//! YeluFilm's own music and sound effects. No recording is stored or shipped: [`render`] computes each sound from the
//! code in this crate, the same way every time, so nobody else holds rights in it. The person who makes a film may use
//! it anywhere, also commercially, without naming anyone.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

mod catalog;
mod dsp;
mod effects;
mod instruments;
mod music;

pub use catalog::{GROUPS, Kind, SOUNDS, Sound, find};
pub use dsp::RATE;

/// The lengths of music, in seconds.
pub const MIN_SECONDS: f32 = 10.0;
pub const MAX_SECONDS: f32 = 600.0;
pub const DEFAULT_SECONDS: f32 = 60.0;

/// A stereo sound at [`RATE`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Audio {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl Audio {
    pub fn seconds(&self) -> f64 {
        self.left.len() as f64 / f64::from(RATE)
    }
    /// Left and right samples in turn.
    pub fn interleaved(&self) -> Vec<f32> {
        self.left.iter().zip(&self.right).flat_map(|(l, r)| [*l, *r]).collect()
    }
}

/// Computes a sound. Music lasts about `seconds`: it ends on a whole bar, so its end is a real one. An effect has its
/// own length. `None` for an id the library does not have.
pub fn render(id: &str, seconds: f32) -> Option<Audio> {
    let sound = find(id)?;
    let mix = match &sound.tune {
        Some(tune) => {
            let seconds = if seconds.is_finite() { seconds.clamp(MIN_SECONDS, MAX_SECONDS) } else { DEFAULT_SECONDS };
            music::render(tune, seconds)
        }
        None => effects::render(id)?,
    };
    Some(Audio { left: mix.left, right: mix.right })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry sounds: audible, without clipping, silent at both ends, and in a group that is shown.
    #[test]
    fn every_sound_of_the_library_plays_cleanly() {
        for (i, sound) in SOUNDS.iter().enumerate() {
            assert!(SOUNDS[..i].iter().all(|other| other.id != sound.id && other.name != sound.name), "{} is there twice", sound.id);
            assert!(GROUPS.contains(&sound.group), "{}: group {}", sound.id, sound.group);
            let audio = render(sound.id, 20.0).unwrap_or_else(|| panic!("{} has no sound", sound.id));
            for channel in [&audio.left, &audio.right] {
                let peak = channel.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
                assert!(channel.iter().all(|x| x.is_finite()) && peak > 0.05 && peak < 1.0, "{}: peak {peak}", sound.id);
                assert!(channel[0].abs() < 0.01 && channel[channel.len() - 1].abs() < 0.01, "{}: it starts or ends with a tick", sound.id);
            }
        }
    }

    #[test]
    fn music_is_about_as_long_as_asked_and_the_same_every_time() {
        for sound in SOUNDS.iter().filter(|sound| sound.kind() == Kind::Music) {
            let seconds = render(sound.id, 30.0).unwrap().seconds();
            assert!((22.0..38.0).contains(&seconds), "{}: {seconds} s", sound.id);
        }
        assert_eq!(render("morning-light", 12.0), render("morning-light", 12.0));
        assert!(render("nothing", 1.0).is_none());
    }
}
