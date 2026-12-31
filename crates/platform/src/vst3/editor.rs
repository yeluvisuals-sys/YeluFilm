//! The window a plug-in draws itself.
//!
//! The window has an instance of its own, apart from the ones that play: it never hears the sound, so
//! meters in it stay still. What is changed in it goes to the project ([`WindowNews`]), and from there
//! to the instances that play. Everything here but [`Windows`] runs on the plug-in thread.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use filmcraft_project::EffectInstance;
use filmcraft_render::plugins::{PluginWindow, WindowNews, state_of};
use filmcraft_time::Tick;
use vst3::Steinberg::Vst::IEditControllerTrait;

use super::host::{self, Instance};
use super::{Entry, Host, param_id};
use crate::ofx::lock;

/// Asking a plug-in for its state can take a while, so it waits until the mouse rests.
const REST: Duration = Duration::from_millis(300);

/// What the window and the rest of YeluFilm tell each other.
#[derive(Default)]
struct Shared {
    entry: Option<Arc<Entry>>,
    open: bool,
    /// What was changed in the window: settings by their place in the list, and the state.
    news: (Vec<(usize, f64)>, Option<String>),
    /// What the project holds, as far as known here.
    values: Vec<f32>,
    state: String,
    /// What the project changed: the state, and settings by their place in the list.
    asked: (Option<String>, Vec<(usize, f32)>),
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn shared<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    f(lock(&SHARED).get_or_insert_default())
}

/// The settings of `effect` at `t`, in the order of the plug-in's list.
fn values_of(entry: &Entry, effect: &EffectInstance, t: Tick) -> Vec<f32> {
    let value = |p: &host::ParamInfo| effect.params.get(&param_id(p)).map_or(p.shown as f32, |v| v.scalar_at(t) as f32);
    entry.info.params.iter().map(value).collect()
}

pub struct Editor {
    entry: Arc<Entry>,
    instance: Instance,
    /// The state of a new instance, for a project that has none.
    first: Option<String>,
    /// Where each setting stands, 0 to 1.
    positions: Vec<f64>,
    /// Something changed at this time that the project's state doesn't have yet.
    unsaved: Option<Instant>,
}

impl Editor {
    pub fn new(entry: Arc<Entry>, instance: Instance, values: &[f32], state: &str) -> Self {
        let mut new = Self { positions: entry.info.params.iter().map(|p| p.default).collect(), entry, first: instance.state(), instance, unsaved: None };
        new.show(Some(state).filter(|s| !s.is_empty()), &values.iter().copied().enumerate().collect::<Vec<_>>());
        new
    }

    #[cfg(test)]
    pub fn instance(&self) -> &Instance {
        &self.instance
    }

    /// Settings only reach the sound half, which makes the state, together with sound.
    fn feed(&mut self, settings: &[(u32, f64)]) {
        let (mut left, mut right) = ([0.0; 64], [0.0; 64]);
        self.instance.process(&mut [&mut left, &mut right], settings);
    }

    /// Take over what the project has.
    pub fn show(&mut self, state: Option<&str>, values: &[(usize, f32)]) {
        if let Some(state) = state {
            let state = if state.is_empty() { self.first.as_deref().unwrap_or_default() } else { state };
            self.instance.load(state);
        }
        let mut changed = vec![];
        for &(i, value) in values {
            let Some(p) = self.entry.info.params.get(i) else { continue };
            self.positions[i] = p.position(f64::from(value));
            changed.push((p.id, self.positions[i]));
        }
        if let Some(c) = self.instance.controller() {
            for &(id, at) in &changed {
                // SAFETY: a controller that has been initialized, on its thread.
                unsafe { c.setParamNormalized(id, at) };
            }
        }
        self.feed(&changed);
        // What it says about these changes is no news.
        if let Some(app) = self.instance.app() {
            app.take_edits();
            app.take_changed();
        }
    }

    /// What was changed in the window; `last` doesn't wait for the mouse to rest.
    pub fn news(&mut self, last: bool) -> (Vec<(usize, f64)>, Option<String>) {
        let mut out = vec![];
        let (edits, other) = self.instance.app().map_or_else(Default::default, |a| (a.take_edits(), a.take_changed()));
        if !edits.is_empty() || other {
            self.unsaved = Some(Instant::now());
        }
        if !edits.is_empty() {
            self.feed(&edits);
            for (id, at) in edits {
                if let Some(i) = self.entry.info.params.iter().position(|p| p.id == id) {
                    self.positions[i] = at;
                    out.push((i, self.entry.info.params[i].shown_at(at)));
                }
            }
        }
        if self.unsaved.is_none_or(|since| !last && since.elapsed() < REST) {
            return (out, None);
        }
        self.unsaved = None;
        // A preset chosen in the window can move settings without a word about each.
        let mut moved = vec![];
        if let Some(c) = self.instance.controller() {
            for (i, p) in self.entry.info.params.iter().enumerate() {
                // SAFETY: a controller that has been initialized, on its thread.
                let at = unsafe { c.getParamNormalized(p.id) };
                if at.is_finite() && (at - self.positions[i]).abs() > 1e-6 {
                    self.positions[i] = at.clamp(0.0, 1.0);
                    moved.push((p.id, self.positions[i]));
                    out.push((i, p.shown_at(at)));
                }
            }
        }
        if !moved.is_empty() {
            self.feed(&moved);
        }
        (out, self.instance.state())
    }
}

struct Open {
    editor: Editor,
    // Closed before the editor goes: it shows a part of it.
    window: Option<window::Window>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

pub fn is_open() -> bool {
    OPEN.with_borrow(Option::is_some)
}

/// Pass on what changed on either side. Between messages, on the plug-in thread.
pub fn tick() {
    // Out of its place while it works: a plug-in may handle messages in the middle of a call.
    let Some(mut open) = OPEN.take() else { return };
    let (state, values) = shared(|s| std::mem::take(&mut s.asked));
    if state.is_some() || !values.is_empty() {
        open.editor.show(state.as_deref(), &values);
    }
    let closed = open.window.as_ref().is_none_or(window::Window::is_closed);
    publish(&mut open.editor, closed);
    if closed {
        end(open);
    } else {
        OPEN.set(Some(open));
    }
}

fn publish(editor: &mut Editor, last: bool) {
    let (edits, state) = editor.news(last);
    shared(|s| {
        for (i, value) in edits {
            s.news.0.retain(|(j, _)| *j != i);
            s.news.0.push((i, value));
        }
        if state.is_some() {
            s.news.1 = state;
        }
        s.open = !last;
    });
}

fn end(mut open: Open) {
    drop(open.window.take());
}

fn close() {
    if let Some(mut open) = OPEN.take() {
        publish(&mut open.editor, true);
        end(open);
    }
}

/// The plug-in window as the rest of YeluFilm sees it.
pub struct Windows(pub Arc<Host>);

impl PluginWindow for Windows {
    fn open(&self, effect: &EffectInstance, t: Tick) -> Result<(), String> {
        let entry = self.0.entry(&effect.effect).ok_or("This plug-in is not installed.")?;
        let (values, state) = (values_of(&entry, effect, t), state_of(effect).to_owned());
        let opened = host::at_home(move || {
            close();
            let instance = host::start(&entry.path, &entry.info.identifier, 48_000.0)?;
            let editor = Editor::new(Arc::clone(&entry), instance, &values, &state);
            let window = window::Window::open(&editor.instance, &entry.info.name)?;
            *lock(&SHARED) = Some(Shared { entry: Some(entry), open: true, values, state, ..Shared::default() });
            OPEN.set(Some(Open { editor, window: Some(window) }));
            Ok(())
        });
        opened.unwrap_or_else(|| Err("no thread for sound plug-ins".into()))
    }

    fn news(&self) -> WindowNews {
        shared(Shared::tell)
    }

    fn show(&self, effect: &EffectInstance, t: Tick) {
        let Some(entry) = self.0.entry(&effect.effect) else { return };
        let (values, state) = (values_of(&entry, effect, t), state_of(effect));
        shared(|s| s.follow(&values, state));
    }

    fn close(&self) {
        host::at_home(close);
    }
}

impl Shared {
    /// Hand over the news, which the project is taken to have from then on.
    fn tell(&mut self) -> WindowNews {
        let (edits, state) = std::mem::take(&mut self.news);
        for (i, value) in &edits {
            if let Some(v) = self.values.get_mut(*i) {
                *v = *value as f32;
            }
        }
        if let Some(state) = &state {
            state.clone_into(&mut self.state);
        }
        let id = |i: usize| Some(param_id(self.entry.as_ref()?.info.params.get(i)?));
        WindowNews { open: self.open, edits: edits.into_iter().filter_map(|(i, v)| Some((id(i)?, v))).collect(), state }
    }

    /// The project has these values now; the window is told of those it didn't make itself.
    fn follow(&mut self, values: &[f32], state: &str) {
        let other_state = self.state != state;
        if other_state {
            state.clone_into(&mut self.state);
            self.asked.0 = Some(state.to_owned());
        }
        for (i, value) in values.iter().enumerate() {
            if other_state || self.values.get(i) != Some(value) {
                self.asked.1.retain(|(j, _)| *j != i);
                self.asked.1.push((i, *value));
            }
        }
        self.values = values.to_vec();
    }
}

#[cfg(windows)]
#[path = "window.rs"]
mod window;

#[cfg(not(windows))]
mod window {
    use super::Instance;

    pub enum Window {}

    impl Window {
        pub fn open(_of: &Instance, _title: &str) -> Result<Self, String> {
            Err("Plug-ins can only open their own window on Windows.".into())
        }
        pub fn is_closed(&self) -> bool {
            match *self {}
        }
    }
}
