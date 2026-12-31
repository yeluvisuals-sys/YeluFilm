//! VST3 plug-ins as audio effects: finding them, listing them, and running clips and tracks through
//! them.
//!
//! [`install`] looks in the folders the standard names and in YeluFilm's own `Plug-ins` folder;
//! `plugin_files` reads what they hold. A plug-in gets stereo sound (or mono, once for each
//! channel) in 32 bit, and its settings for each block. On Windows
//! `editor` opens the window a plug-in draws itself, and keeps what is changed there in the project.
//! What it doesn't get yet: side chains and notes. Instruments are left out. Windows and Linux only. The interfaces come from the `vst3` crate
//! (MIT OR Apache-2.0).

mod com;
mod editor;
mod host;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use filmcraft_audio_dsp::effects::PlugIns;
use filmcraft_audio_dsp::{AudioEffect, ParamSpec};
use filmcraft_project::ParamValue;
use filmcraft_project::effect::{EffectDef, EffectKind, ParamDef, ParamKind};
use filmcraft_render::plugins::{AUDIO_PREFIX, Found, PluginReport};

use crate::ofx::{keep, lock};
use crate::plugin_files::{self, Outcome, Search};
use host::{BLOCK, Instance, ParamInfo, PluginInfo, Scale};

/// Bump when [`PluginInfo`] changes meaning.
const CACHE_VERSION: u32 = 1;
/// How the program that reads a file is told what it is.
pub(crate) const KIND: &str = "vst3";
/// Instances kept for the next clip or jump on the timeline: starting a plug-in can take a second.
const IDLE: usize = 4;

/// Where VST3 plug-ins are installed on this system.
fn system_folders() -> Vec<PathBuf> {
    if cfg!(windows) {
        let common = std::env::var_os("CommonProgramFiles").map_or_else(|| PathBuf::from(r"C:\Program Files\Common Files"), PathBuf::from);
        let own = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join("Common").join("VST3"));
        std::iter::once(common.join("VST3")).chain(own).collect()
    } else if cfg!(target_os = "macos") {
        vec![]
    } else {
        let own = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".vst3"));
        own.into_iter().chain(["/usr/lib/vst3".into(), "/usr/local/lib/vst3".into()]).collect()
    }
}

/// The plug-in binaries under `folder`: `<name>.vst3` files, and in `<name>.vst3` folders the one for
/// this system.
fn binaries(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let is_plugin = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vst3"));
        let binary = if !path.is_dir() {
            (is_plugin && cfg!(windows)).then(|| path.clone())
        } else if is_plugin {
            let (system, extension) = if cfg!(windows) { ("x86_64-win", "vst3") } else { ("x86_64-linux", "so") };
            path.file_stem().map(|name| {
                let mut file = name.to_owned();
                file.push(".");
                file.push(extension);
                path.join("Contents").join(system).join(file)
            })
        } else {
            if depth > 0 {
                binaries(&path, depth - 1, out);
            }
            None
        };
        if let Some(binary) = binary.filter(|b| b.is_file() && !out.contains(b)) {
            out.push(binary);
        }
    }
}

/// An instance and the values its settings have, in the order of [`PluginInfo::params`].
struct Ready {
    /// More than one when the plug-in takes fewer channels than there are.
    instances: Vec<Instance>,
    values: Vec<f32>,
    /// The state from the project it was given last; empty for its own.
    state: String,
    /// Its own state, from before it was given one.
    first: Option<String>,
}

impl Ready {
    fn new(instances: Vec<Instance>, info: &PluginInfo) -> Self {
        Self { instances, values: info.params.iter().map(|p| p.shown as f32).collect(), state: String::new(), first: None }
    }

    fn load(&mut self) {
        if self.first.is_none() {
            self.first = self.instances.first().and_then(Instance::state_at_home);
        }
        let state = if self.state.is_empty() { self.first.as_deref().unwrap_or("") } else { &self.state };
        self.instances.iter_mut().for_each(|i| i.load(state));
    }
}

struct Entry {
    info: PluginInfo,
    /// The effect id, for as long as the program runs.
    id: &'static str,
    path: PathBuf,
    /// Where each setting is in the list, by its id in the project.
    index: BTreeMap<String, usize>,
    /// Instances not in use, with the sample rate and channels they were made for.
    idle: Mutex<Vec<(u32, usize, Ready)>>,
}

fn param_id(p: &ParamInfo) -> String {
    format!("p{}", p.id)
}

impl Entry {
    fn new(info: PluginInfo, path: &Path) -> Self {
        let index = info.params.iter().enumerate().map(|(i, p)| (param_id(p), i)).collect();
        Self { id: keep(&format!("{AUDIO_PREFIX}{}", info.identifier)), info, path: path.to_owned(), index, idle: Mutex::default() }
    }

    fn ready(&self, rate: u32, channels: usize) -> Result<Ready, String> {
        let idle = {
            let mut idle = lock(&self.idle);
            idle.iter().position(|(r, c, _)| (*r, *c) == (rate, channels)).map(|i| idle.swap_remove(i).2)
        };
        if let Some(mut ready) = idle {
            ready.instances.iter_mut().for_each(Instance::reset);
            return Ok(ready);
        }
        let count = channels.div_ceil(self.info.channels.max(1));
        let instances = (0..count).map(|_| host::start(&self.path, &self.info.identifier, f64::from(rate))).collect::<Result<_, _>>()?;
        Ok(Ready::new(instances, &self.info))
    }

    fn def(&self) -> EffectDef {
        EffectDef {
            id: self.id,
            name: keep(&self.info.name),
            kind: EffectKind::Audio,
            category: Box::leak(Box::new(["Audio Effects", "Plug-ins"])),
            params: self.info.params.iter().map(param_def).collect(),
            intrinsic: false,
            accelerated: false,
            float32: false,
            yuv: false,
        }
    }
}

fn param_def(p: &ParamInfo) -> ParamDef {
    let (kind, default) = match &p.scale {
        Scale::Names(names) => {
            let names: Vec<_> = names.iter().map(|n| keep(n)).collect();
            (ParamKind::Choice(Box::leak(names.into_boxed_slice())), ParamValue::Choice(p.shown.max(0.0) as u32))
        }
        scale => {
            let (lo, hi) = match scale {
                Scale::Table(t) => {
                    let (a, b) = (t.first().copied().unwrap_or(0.0), t.last().copied().unwrap_or(1.0));
                    (a.min(b).min(p.shown), a.max(b).max(p.shown))
                }
                _ => (0.0, 100.0),
            };
            let decimals = if hi - lo >= 1000.0 { 0 } else { 2 };
            let unit = if p.unit.is_empty() { "" } else { keep(&format!(" {}", p.unit)) };
            (ParamKind::Float { min: lo, max: hi, soft_min: lo, soft_max: hi, unit, decimals }, ParamValue::Float(p.shown))
        }
    };
    ParamDef { id: keep(&param_id(p)), label: keep(&p.label), kind, default, animatable: true, group: None }
}

/// A plug-in in a clip's or track's effects.
struct Running {
    entry: Arc<Entry>,
    rate: u32,
    channels: usize,
    /// `None` when it could not start: the sound passes through.
    ready: Option<Ready>,
    /// Settings that changed since the last block: the plug-in's id and the position, 0 to 1.
    changed: Vec<(u32, f64)>,
    /// It was given another state, which it has yet to load.
    load: bool,
}

impl AudioEffect for Running {
    fn id(&self) -> &'static str {
        self.entry.id
    }
    fn params(&self) -> &'static [ParamSpec] {
        // They are only known at run time, and the project's effect definition has them.
        &[]
    }
    fn set_param(&mut self, id: &str, value: f32) -> bool {
        let Some(&i) = self.entry.index.get(id) else { return false };
        let Some(now) = self.ready.as_mut().and_then(|r| r.values.get_mut(i)) else { return false };
        if *now != value {
            *now = value;
            let p = &self.entry.info.params[i];
            self.changed.retain(|(id, _)| *id != p.id);
            self.changed.push((p.id, p.position(f64::from(value))));
        }
        true
    }
    fn param(&self, id: &str) -> Option<f32> {
        self.ready.as_ref()?.values.get(*self.entry.index.get(id)?).copied()
    }
    fn set_state(&mut self, state: &str) {
        if let Some(ready) = self.ready.as_mut().filter(|r| r.state != state) {
            state.clone_into(&mut ready.state);
            self.load = true;
        }
    }
    fn reset(&mut self) {
        self.ready.iter_mut().flat_map(|r| &mut r.instances).for_each(Instance::reset);
    }
    fn process(&mut self, channels: &mut [&mut [f32]]) {
        let Some(ready) = &mut self.ready else { return };
        if std::mem::take(&mut self.load) {
            ready.load();
            // The project's settings win over the ones in the state.
            self.changed = self.entry.info.params.iter().zip(&ready.values).map(|(p, v)| (p.id, p.position(f64::from(*v)))).collect();
        }
        let n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        let mut at = 0;
        while at < n {
            let end = (at + BLOCK).min(n);
            for (group, instance) in channels.chunks_mut(self.entry.info.channels.max(1)).zip(&mut ready.instances) {
                let mut part: Vec<&mut [f32]> = group.iter_mut().map(|c| &mut c[at..end]).collect();
                instance.process(&mut part, &self.changed);
            }
            self.changed.clear();
            at = end;
        }
    }
    fn latency(&self) -> usize {
        self.ready.as_ref().and_then(|r| r.instances.first()).map_or(0, Instance::latency)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Settings that never reached it would be forgotten, so such an instance isn't kept.
        let Some(ready) = self.ready.take().filter(|_| self.changed.is_empty() && !self.load) else { return };
        let mut idle = lock(&self.entry.idle);
        if idle.len() < IDLE {
            idle.push((self.rate, self.channels, ready));
        }
    }
}

#[derive(Default)]
struct Shelf {
    entries: Vec<Arc<Entry>>,
    problems: Vec<PluginReport>,
}

#[derive(Default)]
struct Host {
    shelf: RwLock<Shelf>,
    /// Plug-ins that could not start, by effect id.
    failed: Mutex<BTreeMap<&'static str, String>>,
}

impl Host {
    /// Add what files hold, and list the plug-ins among the effects.
    fn add_files(&self, files: Vec<(PathBuf, Outcome<PluginInfo>)>) {
        let mut defs = vec![];
        let mut shelf = self.shelf.write().unwrap_or_else(PoisonError::into_inner);
        for (path, outcome) in files {
            shelf.problems.extend(plugin_files::problems(&path, &outcome));
            let Outcome::Read { plugins, .. } = outcome else { continue };
            for info in plugins {
                if shelf.entries.iter().all(|e| e.info.identifier != info.identifier) {
                    let entry = Entry::new(info, &path);
                    defs.push(entry.def());
                    shelf.entries.push(Arc::new(entry));
                }
            }
        }
        drop(shelf);
        filmcraft_project::effect::register_plugins(defs);
    }

    fn entry(&self, id: &str) -> Option<Arc<Entry>> {
        self.shelf.read().unwrap_or_else(PoisonError::into_inner).entries.iter().find(|e| e.id == id).cloned()
    }

    fn list(&self) -> Vec<PluginReport> {
        let failed = lock(&self.failed);
        let shelf = self.shelf.read().unwrap_or_else(PoisonError::into_inner);
        let working =
            shelf.entries.iter().map(|e| PluginReport { name: e.info.name.clone(), problem: failed.get(e.id).cloned(), effect: Some(e.id.to_owned()) });
        working.chain(shelf.problems.iter().cloned()).collect()
    }
}

/// The host the mixer calls.
struct Shared(Arc<Host>);

impl PlugIns for Shared {
    fn create(&self, id: &str, sample_rate: f32, channels: usize) -> Option<Box<dyn AudioEffect>> {
        let entry = self.0.entry(id)?;
        let rate = sample_rate.max(1.0) as u32;
        let ready = entry.ready(rate, channels);
        let mut failed = lock(&self.0.failed);
        match &ready {
            Ok(_) => {
                failed.remove(entry.id);
            }
            Err(why) => {
                if failed.insert(entry.id, why.clone()).as_ref() != Some(why) {
                    log::warn!("plug-in {}: {why}", entry.info.name);
                }
            }
        }
        drop(failed);
        Some(Box::new(Running { entry, rate, channels, ready: ready.ok(), changed: vec![], load: false }))
    }

    fn preroll(&self, id: &str) -> f64 {
        // Long enough for changed settings to have settled, too.
        self.0.entry(id).map_or(0.0, |e| e.info.tail.clamp(0.15, 4.0))
    }
}

/// What a file holds; the answer [`install`] keeps.
pub(crate) fn read(path: &Path) -> Outcome<PluginInfo> {
    let path = path.to_owned();
    let read = host::at_home(move || match host::Module::open(&path) {
        Ok(module) => {
            let (plugins, unusable) = module.describe();
            Outcome::Read { plugins, unusable }
        }
        Err(why) => Outcome::Failed(why),
    });
    read.unwrap_or(Outcome::Crashed)
}

/// In the program that reads plug-ins: end without a window when one crashes.
pub(crate) fn quiet_crashes() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
        // SAFETY: a setting of this process.
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    }
}

/// Find the installed plug-ins and list them among the audio effects, as `ofx::install` does for
/// video.
pub fn install(data: &Path, wait: bool) {
    let mut folders = system_folders();
    folders.push(data.join("Plug-ins"));
    let mut files = vec![];
    for folder in &folders {
        binaries(folder, 4, &mut files);
    }
    let host = Arc::new(Host::default());
    let waiting = Arc::new(AtomicUsize::new(0));
    if !filmcraft_audio_dsp::effects::set_plug_ins(Box::new(Shared(Arc::clone(&host)))) {
        log::warn!("the sound plug-in host was already set");
    }
    filmcraft_render::plugins::set_window(Box::new(editor::Windows(Arc::clone(&host))));
    let (listed, left) = (Arc::clone(&host), Arc::clone(&waiting));
    filmcraft_render::plugins::add_finder(Box::new(move || Found { plugins: listed.list(), waiting: left.load(Ordering::Relaxed) }));
    let search = Search { kind: KIND, version: CACHE_VERSION, files, cache: data.join("plug-ins-sound.json") };
    plugin_files::find(search, wait, &waiting, move |files| host.add_files(files));
}
