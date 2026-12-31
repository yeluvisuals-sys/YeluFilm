//! Mattes: a mask that is a picture per frame instead of a drawn path.
//!
//! A matte comes from a selection made for the user (a person, the sky, an object), so its edge can follow
//! hair or leaves, which no path does. Each frame is a small 8-bit coverage picture over the whole clip frame,
//! deflated on its own so any frame can be read without the ones before it. The project file carries the frames
//! (base64), so a project keeps its selections on another computer.

use std::sync::Arc;

use filmcraft_time::Tick;
use serde::{Deserialize, Serialize};

use crate::gtemplate::{base64_decode, base64_encode};

/// Longest side of a stored matte frame, in pixels.
pub const MATTE_MAX_SIDE: u32 = 960;
/// Largest side a project file may name: more is refused before anything is allocated.
const SIDE_LIMIT: u32 = 4096;

/// One frame: its media time and deflated coverage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatteFrame {
    pub time: Tick,
    data: Arc<[u8]>,
}

/// A coverage picture for each frame of a clip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Stored", into = "Stored")]
pub struct Matte {
    width: u32,
    height: u32,
    /// The clip's size in pixels: the matte is spread over it.
    clip: (u32, u32),
    /// By time, one per time.
    frames: Vec<MatteFrame>,
}

impl Matte {
    /// An empty matte of `width` × `height` coverage pixels for a clip of `clip` pixels; `None` for a size no matte
    /// has.
    pub fn new(width: u32, height: u32, clip: (u32, u32)) -> Option<Self> {
        let ok = |side: u32| (1..=SIDE_LIMIT).contains(&side);
        (ok(width) && ok(height) && clip.0 > 0 && clip.1 > 0).then(|| Self { width, height, clip, frames: Vec::new() })
    }

    /// The matte size for a clip of `w` × `h` pixels.
    pub fn size_for(w: u32, h: u32) -> (u32, u32) {
        let (w, h) = (w.max(1), h.max(1));
        let scale = (f64::from(MATTE_MAX_SIDE) / f64::from(w.max(h))).min(1.0);
        let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
        (side(w), side(h))
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    /// The clip's size in pixels.
    pub fn clip(&self) -> (u32, u32) {
        self.clip
    }
    pub fn frames(&self) -> &[MatteFrame] {
        &self.frames
    }

    /// Stores the coverage of the frame at `time` (row by row, 0 = outside, 255 = inside), over the one there was.
    /// Returns whether the picture has the matte's size.
    pub fn put(&mut self, time: Tick, coverage: &[u8]) -> bool {
        if coverage.len() != self.width as usize * self.height as usize {
            return false;
        }
        let frame = MatteFrame { time, data: miniz_oxide::deflate::compress_to_vec(coverage, 6).into() };
        match self.frames.binary_search_by_key(&time, |f| f.time) {
            Ok(i) => self.frames[i] = frame,
            Err(i) => self.frames.insert(i, frame),
        }
        true
    }

    /// The coverage at media time `t`: the frame nearest to it. `None` without frames or for a damaged one.
    pub fn coverage_at(&self, t: Tick) -> Option<Vec<u8>> {
        let after = self.frames.partition_point(|f| f.time < t);
        let distance = |i: &usize| self.frames.get(*i).map_or(i64::MAX, |f| (f.time.0.saturating_sub(t.0)).saturating_abs());
        let nearest = [after.checked_sub(1), Some(after)].into_iter().flatten().min_by_key(distance)?;
        let size = self.width as usize * self.height as usize;
        let out = miniz_oxide::inflate::decompress_to_vec_with_limit(&self.frames.get(nearest)?.data, size).ok()?;
        (out.len() == size).then_some(out)
    }
}

/// How the project file holds a matte.
#[derive(Clone, Serialize, Deserialize)]
struct Stored {
    width: u32,
    height: u32,
    clip: (u32, u32),
    frames: Vec<(Tick, String)>,
}

impl From<Matte> for Stored {
    fn from(m: Matte) -> Self {
        Self { width: m.width, height: m.height, clip: m.clip, frames: m.frames.iter().map(|f| (f.time, base64_encode(&f.data))).collect() }
    }
}

impl TryFrom<Stored> for Matte {
    type Error = &'static str;
    fn try_from(s: Stored) -> Result<Self, Self::Error> {
        let mut matte = Matte::new(s.width, s.height, s.clip).ok_or("a matte of an impossible size")?;
        for (time, data) in s.frames {
            matte.frames.push(MatteFrame { time, data: base64_decode(&data).ok_or("a damaged matte frame")?.into() });
        }
        matte.frames.sort_by_key(|f| f.time);
        matte.frames.dedup_by_key(|f| f.time);
        Ok(matte)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matte_survives_the_project_file_and_gives_the_nearest_frame() {
        let mut m = Matte::new(3, 2, (30, 20)).unwrap();
        assert!(m.put(Tick(200), &[9; 6]));
        assert!(m.put(Tick(100), &[0, 1, 2, 3, 4, 255]));
        assert!(!m.put(Tick(300), &[1; 5]), "a picture of another size is refused");
        let back: Matte = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(back, m);
        assert_eq!(back.coverage_at(Tick(0)).unwrap(), [0, 1, 2, 3, 4, 255]);
        assert_eq!(back.coverage_at(Tick(149)).unwrap(), [0, 1, 2, 3, 4, 255]);
        assert_eq!(back.coverage_at(Tick(900)).unwrap(), [9; 6]);
    }

    #[test]
    fn hostile_files_are_refused_or_read_as_no_coverage() {
        for (text, opens) in [
            (r#"{"width":0,"height":2,"clip":[8,8],"frames":[]}"#, false),
            (r#"{"width":4000000000,"height":4000000000,"clip":[8,8],"frames":[]}"#, false),
            (r#"{"width":2,"height":2,"clip":[8,8],"frames":[[0,"@@@"]]}"#, false),
            (r#"{"width":2,"height":2,"clip":[8,8],"frames":[[0,"AAAA"]]}"#, true),
        ] {
            let read = serde_json::from_str::<Matte>(text);
            assert_eq!(read.is_ok(), opens, "{text}");
            assert!(read.ok().and_then(|m| m.coverage_at(Tick(0))).is_none());
        }
    }
}
