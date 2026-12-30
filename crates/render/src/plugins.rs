//! Video effects that come from installed plug-ins. The host itself loads foreign code, so it lives in
//! `filmcraft-platform`; it registers here, and the renderer calls it like any other effect.

use std::sync::{Mutex, OnceLock, PoisonError};

use filmcraft_project::EffectInstance;
use filmcraft_time::Tick;
use rayon::prelude::*;

use crate::effects::{FxCtx, enc};
use crate::image::Image;

/// Effect ids of OpenFX plug-ins start with this.
pub const PREFIX: &str = "ofx:";
/// Effect ids of VST3 plug-ins start with this. They reach the mixer through
/// `filmcraft_audio_dsp::effects::set_plug_ins`.
pub const AUDIO_PREFIX: &str = "vst3:";

/// The picture a plug-in works on, and where it is in time.
pub struct PluginFrame<'a> {
    pub w: usize,
    pub h: usize,
    /// Working pixels per full-resolution pixel.
    pub scale: f64,
    /// Seconds from the start of the clip, and how long the clip is.
    pub seconds: f64,
    pub duration: f64,
    pub frame_rate: f64,
    /// The clip's picture `dt` seconds from now, in the same format and size.
    pub other: &'a (dyn Fn(f64) -> Option<Vec<f32>> + Sync),
}

/// An installed plug-in, or a file that isn't usable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginReport {
    pub name: String,
    /// Its effect id, when it is listed among the effects.
    pub effect: Option<String>,
    pub problem: Option<String>,
}

pub trait PluginHost: Send + Sync {
    /// Render `effect` on display-encoded, premultiplied RGBA rows, top first. On an error `px` is
    /// left as it was.
    fn render(&self, effect: &EffectInstance, t: Tick, px: &mut [f32], frame: &PluginFrame<'_>) -> Result<(), String>;
}

static HOST: OnceLock<Box<dyn PluginHost>> = OnceLock::new();

pub fn set_host(host: Box<dyn PluginHost>) {
    if HOST.set(host).is_err() {
        log::warn!("the plug-in host was already set");
    }
}

/// Something that finds plug-ins, and can say what it found.
type Finder = Box<dyn Fn() -> Found + Send + Sync>;
static FINDERS: Mutex<Vec<Finder>> = Mutex::new(Vec::new());

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub plugins: Vec<PluginReport>,
    /// Files that are still to be read.
    pub waiting: usize,
}

pub fn add_finder(finder: Finder) {
    FINDERS.lock().unwrap_or_else(PoisonError::into_inner).push(finder);
}

/// Every installed plug-in, and what is wrong with those that don't work.
pub fn list() -> Found {
    let mut all = Found::default();
    for find in FINDERS.lock().unwrap_or_else(PoisonError::into_inner).iter() {
        let found = find();
        all.plugins.extend(found.plugins);
        all.waiting += found.waiting;
    }
    all
}

/// Linear premultiplied samples to display-encoded premultiplied ones, the signal plug-ins expect.
fn encoded(px: &[f32]) -> Vec<f32> {
    let mut out = px.to_vec();
    out.par_chunks_exact_mut(4).for_each(|p| {
        let a = p[3];
        if a > 0.0 {
            let c = enc([p[0] / a, p[1] / a, p[2] / a]);
            p[..3].copy_from_slice(&c.map(|v| v * a));
        }
    });
    out
}

fn decode(px: &mut [f32]) {
    px.par_chunks_exact_mut(4).for_each(|p| {
        let a = p[3];
        if a > 0.0 {
            for v in &mut p[..3] {
                *v = filmcraft_color::srgb_to_linear((*v / a).max(0.0)) * a;
            }
        }
    });
}

/// Without the plug-in, or when it fails, the picture stays as it is.
pub(crate) fn apply(img: &mut Image, e: &EffectInstance, cx: &FxCtx) {
    let Some(host) = HOST.get() else { return };
    let (w, h) = (img.w, img.h);
    let other = |dt: f64| cx.env?.frame(dt, e).filter(|i| (i.w, i.h) == (w, h)).map(|i| encoded(&i.px));
    let frame = PluginFrame {
        w,
        h,
        scale: f64::from(cx.px_scale),
        seconds: cx.seconds,
        duration: cx.env.map_or(cx.seconds, |env| env.clip_seconds()),
        frame_rate: cx.frame_rate,
        other: &other,
    };
    let mut px = encoded(&img.px);
    if host.render(e, cx.t, &mut px, &frame).is_ok() {
        decode(&mut px);
        img.px = px;
    }
}
