//! Finding out what plug-in files hold, without letting a bad one take the app down.
//!
//! Each file YeluFilm hasn't seen is read once by a second copy of the program ([`run_child`]): when
//! a plug-in crashes or hangs there, only that copy ends, and the file is left out from then on,
//! until it changes. The answers are kept in a cache file, so later starts load a plug-in only when a
//! clip uses it.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use filmcraft_render::plugins::PluginReport;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The first argument of the copy that reads one file: then the kind, the file, and where the
/// answer goes.
const CHILD: &str = "--read-plug-in";
/// A plug-in that isn't read by then is stuck, or waits for an answer in a window of its own.
const PATIENCE: Duration = Duration::from_secs(90);

/// What came of a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Outcome<T> {
    /// The program that read it ended.
    Crashed,
    Failed(String),
    Read {
        plugins: Vec<T>,
        unusable: Vec<String>,
    },
}

#[derive(Clone, Serialize, Deserialize)]
struct Seen<T> {
    modified: u64,
    size: u64,
    outcome: Outcome<T>,
}

#[derive(Serialize, Deserialize)]
pub struct Cache<T> {
    version: u32,
    files: BTreeMap<PathBuf, Seen<T>>,
}

fn stamp(path: &Path) -> (u64, u64) {
    let Ok(m) = std::fs::metadata(path) else { return (0, 0) };
    let modified = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    (modified, m.len())
}

impl<T: Clone + Serialize + DeserializeOwned> Cache<T> {
    /// `version` changes when `T` changes meaning, so old answers are asked again.
    pub fn read(path: &Path, version: u32) -> Self {
        let read = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Self>(&b).ok());
        read.filter(|c| c.version == version).unwrap_or(Self { version, files: BTreeMap::new() })
    }

    pub fn write(&self, path: &Path) {
        let written = serde_json::to_vec(self).map_err(std::io::Error::other).and_then(|b| {
            let new = path.with_extension("new");
            std::fs::write(&new, b)?;
            std::fs::rename(&new, path)
        });
        if let Err(e) = written {
            log::warn!("the plug-in list could not be kept: {e}");
        }
    }

    /// Forget files that are gone.
    pub fn keep_only(&mut self, files: &[PathBuf]) {
        self.files.retain(|path, _| files.contains(path));
    }

    /// What is known about `path` as it is now.
    pub fn known(&self, path: &Path) -> Option<&Outcome<T>> {
        let seen = self.files.get(path)?;
        ((seen.modified, seen.size) == stamp(path)).then_some(&seen.outcome)
    }

    pub fn learn(&mut self, path: &Path, outcome: Outcome<T>) {
        let (modified, size) = stamp(path);
        self.files.insert(path.to_owned(), Seen { modified, size, outcome });
    }
}

/// Whether this program answers in a second copy of itself: it called [`run_child`].
static CAN_RUN_APART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether [`read_apart`] gets answers. Test programs don't.
pub fn can_run_apart() -> bool {
    CAN_RUN_APART.load(Ordering::Relaxed)
}

/// Read `path` in a second copy of this program.
pub fn read_apart<T: DeserializeOwned>(kind: &str, path: &Path) -> Outcome<T> {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let answer = std::env::temp_dir().join(format!("yelufilm-plug-in-{}-{n}.json", std::process::id()));
    let outcome = run(kind, path, &answer);
    if answer.exists()
        && let Err(e) = std::fs::remove_file(&answer)
    {
        log::warn!("{}: {e}", answer.display());
    }
    outcome
}

fn run<T: DeserializeOwned>(kind: &str, path: &Path, answer: &Path) -> Outcome<T> {
    use std::process::{Command, Stdio};
    let started = std::env::current_exe()
        .and_then(|exe| Command::new(exe).arg(CHILD).arg(kind).arg(path).arg(answer).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn());
    let mut child = match started {
        Ok(child) => child,
        Err(e) => return Outcome::Failed(format!("it could not be read: {e}")),
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) | Err(_) => {
                if let Err(e) = child.kill().and_then(|()| child.wait()) {
                    log::warn!("plug-in reader: {e}");
                }
                return Outcome::Failed("It didn't answer when YeluFilm asked what it does.".into());
            }
        }
    }
    // The answer is written last, so without one the copy ended early.
    std::fs::read(answer).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Outcome::Crashed)
}

fn describe(kind: &str, path: &Path) -> serde_json::Result<Vec<u8>> {
    match kind {
        crate::ofx::KIND => serde_json::to_vec(&crate::ofx::read(path)),
        crate::vst3::KIND => serde_json::to_vec(&crate::vst3::read(path)),
        #[cfg(any(target_os = "windows", all(target_os = "linux", target_pointer_width = "64")))]
        crate::qsv::PROBE_KIND => serde_json::to_vec(&crate::qsv::probe_named(path)),
        _ => serde_json::to_vec(&Outcome::<()>::Failed(format!("unknown kind of plug-in {kind}"))),
    }
}

/// Call this first in `main`: when this process is the copy that reads a plug-in, it does that and
/// ends the process.
pub fn run_child() {
    CAN_RUN_APART.store(true, Ordering::Relaxed);
    let args: Vec<OsString> = std::env::args_os().skip(1).take(4).collect();
    let [flag, kind, path, answer] = args.as_slice() else { return };
    if flag != CHILD {
        return;
    }
    crate::vst3::quiet_crashes();
    let done = describe(&kind.to_string_lossy(), Path::new(path)).map_err(std::io::Error::other).and_then(|b| std::fs::write(answer, b));
    // No destructors: a plug-in that crashes while it unloads has already answered.
    std::process::exit(i32::from(done.is_err()));
}

/// Which files to look in, and where the answers are kept.
pub struct Search {
    pub kind: &'static str,
    /// Changes with the meaning of the answers.
    pub version: u32,
    pub files: Vec<PathBuf>,
    pub cache: PathBuf,
}

/// Hand over what `search`'s files hold: at once for files that were read before, and as they are read
/// for new ones. That happens in the background, unless `wait`. `waiting` counts files to be read.
pub fn find<T>(search: Search, wait: bool, waiting: &Arc<AtomicUsize>, found: impl Fn(Vec<(PathBuf, Outcome<T>)>) + Send + 'static)
where
    T: Clone + Serialize + DeserializeOwned + Send + 'static,
{
    let mut cache = Cache::<T>::read(&search.cache, search.version);
    cache.keep_only(&search.files);
    let (mut known, mut new) = (vec![], vec![]);
    for path in search.files {
        match cache.known(&path) {
            Some(outcome) => known.push((path, outcome.clone())),
            None => new.push(path),
        }
    }
    found(known);
    if new.is_empty() {
        return;
    }
    waiting.store(new.len(), Ordering::Relaxed);
    let waiting = Arc::clone(waiting);
    let (kind, file) = (search.kind, search.cache);
    let read = move || {
        // The effect list is made again for each batch, so not for each file.
        let (mut batch, mut since) = (vec![], Instant::now());
        for path in new {
            let outcome = read_apart::<T>(kind, &path);
            cache.learn(&path, outcome.clone());
            cache.write(&file);
            batch.push((path, outcome));
            if since.elapsed() > Duration::from_secs(5) {
                found(std::mem::take(&mut batch));
                since = Instant::now();
            }
            waiting.fetch_sub(1, Ordering::Relaxed);
        }
        found(batch);
    };
    if wait {
        read();
    } else if let Err(e) = std::thread::Builder::new().name("plug-ins".into()).spawn(read) {
        log::warn!("new plug-ins could not be read: {e}");
    }
}

/// What to tell the person about a file, for each part of it that doesn't work.
pub fn problems<T>(path: &Path, outcome: &Outcome<T>) -> Vec<PluginReport> {
    // The bundle's name, as it is in the folder, not the library deep inside it.
    let bundle = path.ancestors().filter(|p| p.extension().is_some_and(|e| ["bundle", "vst3"].iter().any(|x| e.eq_ignore_ascii_case(x)))).last();
    let name = bundle.unwrap_or(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let why = match outcome {
        Outcome::Crashed => vec!["It crashed when YeluFilm asked what it does.".to_owned()],
        Outcome::Failed(why) => vec![why.clone()],
        Outcome::Read { unusable, .. } => unusable.clone(),
    };
    why.into_iter().map(|why| PluginReport { name: name.clone(), effect: None, problem: Some(why) }).collect()
}
