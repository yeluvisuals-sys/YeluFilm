//! OpenFX image effect plug-ins: finding them, listing them among the video effects, and rendering
//! with them.
//!
//! [`install`] looks in the folders the standard names and in YeluFilm's own `Plug-ins` folder;
//! `plugin_files` reads what they hold.
//!
//! What a plug-in gets: RGBA pictures on the CPU (float where it takes them, else 16 or 8 bit),
//! display-encoded and premultiplied, its settings at the current time, and other frames of the
//! clip on request. What it doesn't get yet: a graphics-card context, on-screen handles, its own
//! windows, and curves (parametric parameters). A plug-in that can't work without those is reported
//! as unusable, never listed as working. Written from the OpenFX headers (BSD-3-Clause).

mod host;
mod params;
mod props;
mod suites;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

use filmcraft_project::effect::{EffectDef, EffectKind, ParamDef, ParamKind};
use filmcraft_project::{EffectInstance, ParamValue};
use filmcraft_render::plugins::{Found, PluginFrame, PluginHost, PluginReport};
use filmcraft_time::Tick;

use crate::plugin_files::{self, Outcome, Search};
use host::{Binary, Frame, ParamInfo, Plugin, PluginInfo};
use params::Value;
pub(crate) use props::lock;

/// `OfxStatus`.
type Status = std::ffi::c_int;
const OK: Status = 0;
const FAILED: Status = 1;
const UNKNOWN: Status = 3;
const UNSUPPORTED: Status = 5;
const EXISTS: Status = 6;
const MEMORY: Status = 8;
const BAD_HANDLE: Status = 9;
const BAD_INDEX: Status = 10;
const REPLY_DEFAULT: Status = 14;

/// Effect ids of plug-ins start with this.
pub use filmcraft_render::plugins::PREFIX;

/// Bump when [`PluginInfo`] changes meaning, so old caches are read again from the plug-ins.
const CACHE_VERSION: u32 = 2;

/// How the program that reads a file is told what it is.
pub(crate) const KIND: &str = "ofx";

/// Where OpenFX plug-ins are installed on this system.
fn system_folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> =
        std::env::var_os("OFX_PLUGIN_PATH").map(|v| std::env::split_paths(&v).filter(|p| !p.as_os_str().is_empty()).collect()).unwrap_or_default();
    if cfg!(windows) {
        out.push(
            std::env::var_os("CommonProgramFiles").map_or_else(|| PathBuf::from(r"C:\Program Files\Common Files"), PathBuf::from).join("OFX").join("Plugins"),
        );
    } else if cfg!(target_os = "macos") {
        out.push("/Library/OFX/Plugins".into());
    } else {
        out.push("/usr/OFX/Plugins".into());
    }
    out
}

/// The folder inside a bundle that holds this system's binary.
const ARCHITECTURE: &str = if cfg!(windows) {
    "Win64"
} else if cfg!(target_os = "macos") {
    "MacOS"
} else {
    "Linux-x86-64"
};

/// The plug-in binaries under `folder`: `<name>.ofx.bundle/Contents/<architecture>/<name>.ofx`, at
/// any depth, as the standard has it.
fn binaries(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        // The standard: a folder whose name starts with @ is not searched.
        if name.starts_with('@') || !path.is_dir() {
            continue;
        }
        if let Some(stem) = name.strip_suffix(".bundle") {
            let binary = path.join("Contents").join(ARCHITECTURE).join(stem);
            if binary.is_file() && !out.contains(&binary) {
                out.push(binary);
            }
        } else if depth > 0 {
            binaries(&path, depth - 1, out);
        }
    }
}

/// A plug-in in the list, loaded when it is first used.
struct Entry {
    info: PluginInfo,
    path: PathBuf,
    plugin: OnceLock<Result<Plugin, String>>,
}

impl Entry {
    fn plugin(&self) -> Result<&Plugin, String> {
        let plugin = self.plugin.get_or_init(|| {
            let plugin = Plugin::start(&Binary::open(&self.path)?, self.info.index)?;
            // An update may have put another plug-in in its place since the list was made.
            if plugin.identifier() == self.info.identifier { Ok(plugin) } else { Err(format!("{}: the file changed; start YeluFilm again", self.info.label)) }
        });
        plugin.as_ref().map_err(Clone::clone)
    }
}

#[derive(Default)]
struct Shelf {
    entries: Vec<Arc<Entry>>,
    /// Files and plug-ins that don't work here, with the reason.
    problems: Vec<PluginReport>,
}

#[derive(Default)]
struct Host {
    shelf: RwLock<Shelf>,
    /// Plug-ins that failed while rendering, by effect id.
    failed: Mutex<BTreeMap<String, String>>,
}

fn effect_id(identifier: &str) -> String {
    format!("{PREFIX}{identifier}")
}

impl Host {
    /// Add what files hold, and list the plug-ins among the effects.
    fn add_files(&self, files: Vec<(PathBuf, Outcome<PluginInfo>)>) {
        let mut defs = vec![];
        for (path, outcome) in files {
            self.shelf.write().unwrap_or_else(PoisonError::into_inner).problems.extend(plugin_files::problems(&path, &outcome));
            if let Outcome::Read { plugins, .. } = outcome {
                for info in plugins {
                    defs.push(effect_def(&info));
                    self.add(info, &path, None);
                }
            }
        }
        filmcraft_project::effect::register_plugins(defs);
    }

    /// Add a plug-in; of one that is installed twice, the newest version stays.
    fn add(&self, info: PluginInfo, path: &Path, plugin: Option<Plugin>) {
        let entry = Arc::new(Entry { info, path: path.to_owned(), plugin: plugin.map_or_else(OnceLock::new, |p| OnceLock::from(Ok(p))) });
        let mut shelf = self.shelf.write().unwrap_or_else(PoisonError::into_inner);
        match shelf.entries.iter_mut().find(|e| e.info.identifier == entry.info.identifier) {
            Some(old) if old.info.version >= entry.info.version => {}
            Some(old) => *old = entry,
            None => shelf.entries.push(entry),
        }
    }

    fn entry(&self, effect: &str) -> Option<Arc<Entry>> {
        let identifier = effect.strip_prefix(PREFIX)?;
        self.shelf.read().unwrap_or_else(PoisonError::into_inner).entries.iter().find(|e| e.info.identifier == identifier).cloned()
    }

    fn list(&self) -> Vec<PluginReport> {
        let failed = lock(&self.failed);
        let shelf = self.shelf.read().unwrap_or_else(PoisonError::into_inner);
        let working = shelf.entries.iter().map(|e| {
            let id = effect_id(&e.info.identifier);
            PluginReport { name: e.info.label.clone(), problem: failed.get(&id).cloned(), effect: Some(id) }
        });
        working.chain(shelf.problems.iter().cloned()).collect()
    }
}

/// The host the renderer calls.
struct Shared(Arc<Host>);

impl PluginHost for Shared {
    fn render(&self, e: &EffectInstance, t: Tick, px: &mut [f32], f: &PluginFrame<'_>) -> Result<(), String> {
        self.0.render(e, t, px, f)
    }
}

/// What a file holds; the answer [`install`] keeps.
pub(crate) fn read(path: &Path) -> Outcome<PluginInfo> {
    match Binary::open(path) {
        Ok(binary) => {
            let (good, unusable) = binary.describe();
            Outcome::Read { plugins: good.into_iter().map(|(info, _)| info).collect(), unusable }
        }
        Err(why) => Outcome::Failed(why),
    }
}

/// Text that lives as long as the program: the effect catalogue is made once.
pub(crate) fn keep(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

fn suffixes(kind: &str) -> &'static [&'static str] {
    match kind {
        "OfxParamTypeDouble2D" | "OfxParamTypeInteger2D" => &[".x", ".y"],
        "OfxParamTypeDouble3D" | "OfxParamTypeInteger3D" => &[".x", ".y", ".z"],
        _ => &[""],
    }
}

/// The slider for one number: the plug-in's range, or one that fits its default.
fn number(p: &ParamInfo, i: usize) -> ParamKind {
    let d = p.default.get(i).copied().unwrap_or(0.0);
    let whole = p.kind.contains("Integer");
    let (lo, hi) = p.range.get(i).copied().flatten().unwrap_or_else(|| {
        let reach = (d.abs() * 2.0).max(if whole { 100.0 } else { 1.0 });
        (if d < 0.0 { -reach } else { 0.0 }, reach)
    });
    ParamKind::Float { min: lo.min(d), max: hi.max(d), soft_min: lo, soft_max: hi, unit: "", decimals: if whole { 0 } else { p.digits.max(2) } }
}

fn param_defs(p: &ParamInfo) -> Vec<ParamDef> {
    let group = p.group.as_deref().map(keep);
    let def = |id: &str, label: &str, kind: ParamKind, default: ParamValue, animatable: bool| ParamDef {
        id: keep(id),
        label: keep(label),
        kind,
        default,
        animatable: animatable && p.animates,
        group,
    };
    let options = || -> &'static [&'static str] { Box::leak(p.options.iter().map(|o| keep(o)).collect::<Vec<_>>().into_boxed_slice()) };
    let at = |i: usize| p.default.get(i).copied().unwrap_or(0.0);
    match p.kind.as_str() {
        "OfxParamTypeBoolean" => vec![def(&p.name, &p.label, ParamKind::Bool, ParamValue::Bool(at(0) != 0.0), false)],
        "OfxParamTypeChoice" if !p.options.is_empty() => {
            vec![def(&p.name, &p.label, ParamKind::Choice(options()), ParamValue::Choice(at(0).max(0.0) as u32), false)]
        }
        "OfxParamTypeStrChoice" if !p.options.is_empty() => {
            let chosen = p.option_ids.iter().position(|id| *id == p.default_text).unwrap_or(0);
            vec![def(&p.name, &p.label, ParamKind::Choice(options()), ParamValue::Choice(chosen as u32), false)]
        }
        "OfxParamTypeString" => vec![def(&p.name, &p.label, ParamKind::Text, ParamValue::Text(p.default_text.clone()), false)],
        "OfxParamTypeRGB" | "OfxParamTypeRGBA" => {
            let alpha = if p.kind.ends_with('A') { at(3) } else { 1.0 };
            vec![def(&p.name, &p.label, ParamKind::Color, ParamValue::Color([at(0) as f32, at(1) as f32, at(2) as f32, alpha as f32]), true)]
        }
        "OfxParamTypeChoice" | "OfxParamTypeStrChoice" => vec![],
        kind => suffixes(kind)
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let label = if s.is_empty() { p.label.clone() } else { format!("{} {}", p.label, s.trim_start_matches('.').to_uppercase()) };
                def(&format!("{}{s}", p.name), &label, number(p, i), ParamValue::Float(at(i)), true)
            })
            .collect(),
    }
}

fn effect_def(info: &PluginInfo) -> EffectDef {
    EffectDef {
        id: keep(&effect_id(&info.identifier)),
        name: keep(&info.label),
        kind: EffectKind::Video,
        category: Box::leak(Box::new(["Video Effects", "Plug-ins"])),
        params: info.params.iter().flat_map(param_defs).collect(),
        intrinsic: false,
        accelerated: false,
        float32: info.depth == host::Depth::Float,
        yuv: false,
    }
}

/// A setting's value at `t`, as the plug-in reads it.
fn value_at(p: &ParamInfo, e: &EffectInstance, t: Tick, size: [f64; 2]) -> Value {
    let get = |id: &str| e.param(id).map(|v| v.value_at(t));
    let number = |i: usize, id: &str| {
        let v = get(id).and_then(|v| v.as_f64()).or_else(|| p.default.get(i).copied()).unwrap_or(0.0);
        p.fraction_of.get(i).copied().flatten().map_or(v, |axis| v * size[usize::from(axis.min(1))])
    };
    match (p.kind.as_str(), get(&p.name)) {
        ("OfxParamTypeBoolean", Some(ParamValue::Bool(on))) => host::value(vec![f64::from(u8::from(on))], ""),
        ("OfxParamTypeChoice", Some(ParamValue::Choice(c))) => host::value(vec![f64::from(c)], ""),
        ("OfxParamTypeStrChoice", Some(ParamValue::Choice(c))) => host::value(vec![], p.option_ids.get(c as usize).unwrap_or(&p.default_text)),
        ("OfxParamTypeString", Some(ParamValue::Text(s))) => host::value(vec![], &s),
        ("OfxParamTypeRGB" | "OfxParamTypeRGBA", Some(ParamValue::Color(c))) => {
            host::value(c.iter().map(|v| f64::from(*v)).take(params::count(&p.kind)).collect(), "")
        }
        (
            "OfxParamTypeDouble" | "OfxParamTypeInteger" | "OfxParamTypeDouble2D" | "OfxParamTypeInteger2D" | "OfxParamTypeDouble3D" | "OfxParamTypeInteger3D",
            _,
        ) => host::value(suffixes(&p.kind).iter().enumerate().map(|(i, s)| number(i, &format!("{}{s}", p.name))).collect(), ""),
        _ => host::value(p.default.clone(), &p.default_text),
    }
}

impl Host {
    fn render(&self, e: &EffectInstance, t: Tick, px: &mut [f32], f: &PluginFrame<'_>) -> Result<(), String> {
        let entry = self.entry(&e.effect).ok_or_else(|| format!("{} is not installed", e.effect))?;
        let scale = if f.scale.is_finite() && f.scale > 0.0 { f.scale } else { 1.0 };
        let size = [f.w as f64 / scale, f.h as f64 / scale];
        let values: Vec<_> = entry.info.params.iter().map(|p| (p.name.clone(), value_at(p, e, t, size))).collect();
        let rate = if f.frame_rate > 0.0 { f.frame_rate } else { 25.0 };
        let other = |frames: f64| (f.other)(frames / rate);
        let frame =
            Frame { w: f.w, h: f.h, scale, time: (f.seconds * rate).round(), duration: (f.duration * rate).round().max(1.0), frame_rate: rate, other: &other };
        let done = entry.plugin().and_then(|p| p.render(px, entry.info.depth, entry.info.unsafe_threads, &values, &frame));
        if let Err(why) = &done
            && lock(&self.failed).insert(e.effect.clone(), why.clone()).as_ref() != Some(why)
        {
            log::warn!("plug-in: {why}");
        }
        done
    }
}

/// Find the installed plug-ins and list them among the effects; new ones follow in the background,
/// or before this returns with `wait`. `data` is YeluFilm's data folder: its `Plug-ins` folder is
/// searched too, and it keeps the cache.
pub fn install(data: &Path, wait: bool) {
    let mut folders = system_folders();
    folders.push(data.join("Plug-ins"));
    let mut files = vec![];
    for folder in &folders {
        binaries(folder, 6, &mut files);
    }
    let host = Arc::new(Host::default());
    let waiting = Arc::new(AtomicUsize::new(0));
    filmcraft_render::plugins::set_host(Box::new(Shared(Arc::clone(&host))));
    let (listed, left) = (Arc::clone(&host), Arc::clone(&waiting));
    filmcraft_render::plugins::add_finder(Box::new(move || Found { plugins: listed.list(), waiting: left.load(Ordering::Relaxed) }));
    let search = Search { kind: KIND, version: CACHE_VERSION, files, cache: data.join("plug-ins.json") };
    plugin_files::find(search, wait, &waiting, move |files| host.add_files(files));
}
