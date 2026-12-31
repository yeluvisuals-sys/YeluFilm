//! Sequence ▸ Format: the sequence in the shape of a social platform, in one step.
//!
//! | command | what it does |
//! |---|---|
//! | `sequence.format.tiktok` / `.reels` / `.shorts` | 9:16, 1080 × 1920 |
//! | `sequence.format.post` / `.square` | 4:5, 1080 × 1350 and 1:1, 1080 × 1080 |
//! | `sequence.format.youtube` | 16:9, 1920 × 1080 |
//!
//! With clips in the sequence the command makes a copy named after the platform, opens it and leaves the original
//! alone. An empty sequence changes size itself, and without a sequence a new one is made. In the copy, clips that
//! filled the frame fill the new one and follow their subject with Auto Reframe; smaller ones (picture in picture,
//! titles) keep their size against the frame and their relative place. Caption tracks at the bottom move above the
//! part a platform covers.

use filmcraft_project::{CaptionAnchor, EffectInstance, ItemId, ItemKind, ParamValue, Project, Sequence, SequenceSettings, TrackItem, find_effect};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, always, bad};
use crate::{EngineError, Result, Session};

/// A platform's frame, and the parts of it the platform's own buttons and words cover.
#[derive(Debug)]
pub struct Platform {
    pub id: &'static str,
    /// The platform's name, as it is written after the copy's name.
    pub name: &'static str,
    pub size: (u32, u32),
    /// What the app covers at the left, top, right and bottom, as shares of the frame. Measured by others from
    /// ordinary posts: the platforms publish no figures and move their buttons now and then.
    pub covered: Option<[f32; 4]>,
}

const fn covered(left: f32, top: f32, right: f32, bottom: f32) -> Option<[f32; 4]> {
    Some([left / 1080.0, top / 1920.0, right / 1080.0, bottom / 1920.0])
}

pub const PLATFORMS: [Platform; 6] = [
    Platform { id: "tiktok", name: "TikTok", size: (1080, 1920), covered: covered(60.0, 108.0, 120.0, 320.0) },
    Platform { id: "reels", name: "Instagram Reels", size: (1080, 1920), covered: covered(0.0, 210.0, 84.0, 310.0) },
    Platform { id: "shorts", name: "YouTube Shorts", size: (1080, 1920), covered: covered(0.0, 120.0, 96.0, 300.0) },
    Platform { id: "post", name: "Instagram 4:5", size: (1080, 1350), covered: None },
    Platform { id: "square", name: "Instagram 1:1", size: (1080, 1080), covered: None },
    Platform { id: "youtube", name: "YouTube", size: (1920, 1080), covered: None },
];

pub fn platform(id: &str) -> Option<&'static Platform> {
    PLATFORMS.iter().find(|p| p.id == id)
}

/// Whether the clip's picture covers the whole frame where it starts and where it ends.
fn fills_frame(project: &Project, seq: &Sequence, item: &TrackItem) -> bool {
    let Some(src) = project.source_size(item.item) else { return false };
    let par = filmcraft_render::source_par(project, item.item);
    let (w, h) = (f64::from(seq.settings.width), f64::from(seq.settings.height));
    // a picture a few pixels short of the frame (1920 × 1078) still counts
    let slack = 0.02;
    [item.start, (item.end() - Tick(1)).max(item.start)].into_iter().all(|t| {
        let m = filmcraft_render::motion_matrix(seq, item, src, par, item.effect_time_at(t));
        let Some(back) = m.inverse() else { return false };
        [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].into_iter().all(|(x, y)| {
            let p = back.apply(filmcraft_geom::Vec2::new(x, y));
            let (sw, sh) = (f64::from(src.0), f64::from(src.1));
            p.x >= -slack * sw && p.x <= (1.0 + slack) * sw && p.y >= -slack * sh && p.y <= (1.0 + slack) * sh
        })
    })
}

/// Multiply Motion's scale by `k` and put its position through `place`, keyframes included.
fn remap_motion(motion: &mut EffectInstance, k: f64, place: impl Fn(f64, f64) -> (f64, f64)) {
    if let Some(p) = motion.param_mut("position") {
        p.map_values(|v| match v {
            ParamValue::Vec2(v) => {
                let (x, y) = place(v.x, v.y);
                ParamValue::Vec2(filmcraft_geom::Vec2::new(x, y))
            }
            other => other,
        });
    }
    for id in ["scale", "scale_width"] {
        if let Some(p) = motion.param_mut(id) {
            p.map_values(|v| match v {
                ParamValue::Float(s) => ParamValue::Float((s * k).clamp(0.0, 10_000.0)),
                other => other,
            });
        }
    }
}

/// Give `seq` the platform's frame and fit its clips and captions to it. Returns how many clips follow their subject.
fn reshape(project: &Project, seq: &mut Sequence, to: &Platform) -> usize {
    let (w0, h0) = (f64::from(seq.settings.width.max(1)), f64::from(seq.settings.height.max(1)));
    let (w1, h1) = (f64::from(to.size.0), f64::from(to.size.1));
    let (cover, fit) = ((w1 / w0).max(h1 / h0), (w1 / w0).min(h1 / h0));
    // the same shape (4K to 1080p) only scales
    let same_shape = (w1 / h1 - w0 / h0).abs() < 1e-3;
    let old = seq.clone();
    let mut reframed = 0;
    for item in seq.video_tracks.iter_mut().flat_map(|t| &mut t.items) {
        let Some(kind) = project.item(item.item).map(|i| &i.kind) else { continue };
        if matches!(kind, ItemKind::AdjustmentLayer { .. }) {
            continue;
        }
        let fills = !matches!(kind, ItemKind::Graphic { .. }) && fills_frame(project, &old, item);
        let mut k = if fills { cover } else { fit };
        if item.scale_to_frame
            && let Some((sw, sh)) = project.source_size(item.item)
        {
            // the renderer fits this clip to the new frame itself: scale only by what is missing
            let fitted = |w: f64, h: f64| (w / f64::from(sw.max(1))).min(h / f64::from(sh.max(1)));
            k *= fitted(w0, h0) / fitted(w1, h1);
        }
        if let Some(motion) = item.effect_mut("motion") {
            remap_motion(
                motion,
                k,
                |x, y| {
                    if fills { (w1 / 2.0 + cover * (x - w0 / 2.0), h1 / 2.0 + cover * (y - h0 / 2.0)) } else { (x * w1 / w0, y * h1 / h0) }
                },
            );
        }
        if fills
            && !same_shape
            && item.effect("auto_reframe").is_none()
            && let Some(def) = find_effect("auto_reframe")
        {
            item.effects.push(def.instance());
            reframed += 1;
        }
    }
    // Caption sizes count in frame heights: keep them readable against the frame's shorter side.
    let size = ((h0 / w0.min(h0)).recip() * (h1 / w1.min(h1))).recip() as f32;
    let bottom = to.covered.map(|c| c[3] + 0.02);
    for track in &mut seq.caption_tracks {
        track.style.size *= size;
        track.style.outline *= size;
        if let Some(bottom) = bottom.filter(|_| track.style.anchor == CaptionAnchor::Bottom) {
            track.style.margin = track.style.margin.max(bottom);
        }
    }
    seq.settings.width = to.size.0;
    seq.settings.height = to.size.1;
    seq.settings.par = (1, 1);
    reframed
}

/// `name` without the platform a former copy was named after.
fn base_name(name: &str) -> &str {
    PLATFORMS.iter().find_map(|p| name.strip_suffix(p.name)?.strip_suffix(" - ")).unwrap_or(name)
}

fn format(s: &mut Session, id: &str) -> Result<Value> {
    let to = platform(id).ok_or_else(|| bad("sequence.format", "unknown platform"))?;
    let Some(from) = s.state.active_sequence.filter(|id| s.project.sequence(*id).is_some()) else {
        let made = s.execute("file.newSequence", json!({"name": to.name, "width": to.size.0, "height": to.size.1, "fps": 30.0}))?;
        return Ok(json!({"sequence": made["sequence"], "platform": to.id, "copied": false, "reframed": 0}));
    };
    let project = s.project.clone();
    let seq = project.sequence(from).ok_or(EngineError::NoSequence)?;
    let empty = seq.all_tracks().all(|t| t.items.is_empty()) && seq.caption_tracks.is_empty();
    if (seq.settings.width, seq.settings.height) == to.size {
        return Ok(json!({"sequence": from.0, "platform": to.id, "copied": false, "reframed": 0}));
    }
    let preset = |q: &mut SequenceSettings| q.preset = format!("{}x{} {}", q.width, q.height, q.frame_rate.label());
    if empty {
        s.edit("Sequence Format", |pr, _| {
            let q = pr.sequence_mut(from).ok_or(EngineError::NoSequence)?;
            reshape(&project, q, to);
            preset(&mut q.settings);
            Ok(())
        })?;
        return Ok(json!({"sequence": from.0, "platform": to.id, "copied": false, "reframed": 0}));
    }
    let name = free_name(&project, &format!("{} - {}", base_name(project.item(from).map_or("", |i| i.name.as_str())), to.name));
    let (copy, reframed) = s.edit("Sequence Format", |pr, st| {
        let copy = pr.duplicate_item(from).ok_or(EngineError::NoSequence)?;
        copy.name = name;
        copy.metadata.retain(|k, _| !crate::project_panel::is_freeform_key(k));
        let copy = copy.id;
        let q = pr.sequence_mut(copy).ok_or(EngineError::NoSequence)?;
        let reframed = reshape(&project, q, to);
        preset(&mut q.settings);
        st.active_sequence = Some(copy);
        if !st.open_sequences.contains(&copy) {
            st.open_sequences.push(copy);
        }
        // the copy's clips have ids of their own
        st.selection.clear();
        st.caption_selection.clear();
        Ok((copy, reframed))
    })?;
    s.events.push(crate::Event::OpenSequence(copy));
    Ok(json!({"sequence": copy.0, "platform": to.id, "copied": true, "reframed": reframed}))
}

/// `name`, or with a number when an item already has it.
fn free_name(project: &Project, name: &str) -> String {
    let taken = |n: &str| project.items.values().any(|i| i.name == n);
    let mut free = name.to_string();
    let mut n = 2u32;
    while taken(&free) {
        free = format!("{name} {n}");
        n = n.saturating_add(1);
    }
    free
}

/// The active sequence's frame, when it is a platform's.
pub fn current(s: &Session) -> Option<(ItemId, (u32, u32))> {
    let id = s.state.active_sequence?;
    let q = s.project.sequence(id)?;
    Some((id, (q.settings.width, q.settings.height)))
}

pub fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, run| CommandSpec {
        id,
        label,
        menu: &["Sequence", "Format"],
        shortcut: None,
        params: "{}",
        enabled: always,
        run,
        journal: true,
        named: NamedKeys::NONE,
    };
    vec![
        spec("sequence.format.tiktok", "TikTok (9:16)", |s, _| format(s, "tiktok")),
        spec("sequence.format.reels", "Instagram Reels (9:16)", |s, _| format(s, "reels")),
        spec("sequence.format.shorts", "YouTube Shorts (9:16)", |s, _| format(s, "shorts")),
        spec("sequence.format.post", "Instagram Post (4:5)", |s, _| format(s, "post")),
        spec("sequence.format.square", "Instagram Square (1:1)", |s, _| format(s, "square")),
        spec("sequence.format.youtube", "YouTube (16:9)", |s, _| format(s, "youtube")),
    ]
}

#[cfg(test)]
mod tests;
