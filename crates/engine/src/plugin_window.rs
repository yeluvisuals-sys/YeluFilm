//! The window a plug-in draws itself, opened on an effect of a clip. The window belongs to
//! `filmcraft-platform` ([`filmcraft_render::plugins::PluginWindow`]); [`pump`] keeps it and the project
//! the same.

use filmcraft_project::{ClipId, EffectInstance, Param, ParamValue};
use filmcraft_render::plugins::{self, AUDIO_PREFIX, STATE, WindowNews};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, bad, clip_p, has_seq};
use crate::{EngineError, Result, Session};

/// The effect whose window is open.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenWindow {
    clip: ClipId,
    index: usize,
    effect: String,
    epoch: u64,
}

pub fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, params, run| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut: None,
        params,
        enabled: has_seq,
        run,
        journal: false,
        named: NamedKeys::NONE,
    };
    vec![
        spec("effects.openPlugInWindow", "Open Plug-in Window", r#"{"clip":id,"effect":index}"#, open),
        spec("effects.closePlugInWindow", "Close Plug-in Window", "{}", |s, _| {
            close(s);
            Ok(Value::Null)
        }),
    ]
}

/// Whether the effect is of a kind that can have a window.
pub fn can_open(effect: &str) -> bool {
    effect.starts_with(AUDIO_PREFIX) && plugins::window().is_some()
}

fn open(s: &mut Session, p: &Value) -> Result<Value> {
    let fail = |why: String| bad("effects.openPlugInWindow", why);
    let clip = clip_p(p, "clip").ok_or_else(|| fail("need `clip`".into()))?;
    let index = p.get("effect").and_then(Value::as_u64).ok_or_else(|| fail("need `effect`, its place in the clip's effects".into()))? as usize;
    if !s.shows_windows {
        return Err(fail("a plug-in's window only opens in YeluFilm's own window, not headless; use effects.setParam".into()));
    }
    let window = plugins::window().ok_or_else(|| fail("this YeluFilm can't open plug-in windows".into()))?;
    close(s);
    let (effect, t) = at(s, clip, index).ok_or_else(|| fail("no such effect on clip".into()))?;
    if !effect.effect.starts_with(AUDIO_PREFIX) {
        return Err(fail("this effect has no window of its own".into()));
    }
    window.open(&effect, t).map_err(EngineError::Other)?;
    s.plugin_window = Some(OpenWindow { clip, index, effect: effect.effect, epoch: s.document_epoch });
    Ok(Value::Null)
}

fn close(s: &mut Session) {
    if s.plugin_window.is_some()
        && let Some(window) = plugins::window()
    {
        window.close();
        pump(s);
        s.plugin_window = None;
    }
}

/// An effect of a clip in the sequence that is shown, and the time its settings are read at.
fn at(s: &Session, clip: ClipId, index: usize) -> Option<(EffectInstance, Tick)> {
    let seq = s.active_sequence()?;
    let (_, it) = seq.find_item(clip)?;
    let t = it.effect_time_at(it.playhead_edit_time(s.playhead(), seq.settings.frame_rate));
    Some((it.effects.get(index)?.clone(), t))
}

/// Bring the window's changes into the project and the project's into the window. Call it often;
/// `true` while a window is open.
pub fn pump(s: &mut Session) -> bool {
    let (Some(mut open), Some(window)) = (s.plugin_window.clone(), plugins::window()) else { return false };
    let news = window.news();
    // The effect may have moved among the clip's effects.
    let here = |s: &Session, i: usize| at(s, open.clip, i).is_some_and(|(e, _)| e.effect == open.effect);
    let index = if s.document_epoch != open.epoch {
        None
    } else if here(s, open.index) {
        Some(open.index)
    } else {
        let count = s.active_sequence().and_then(|q| q.find_item(open.clip)).map_or(0, |(_, it)| it.effects.len());
        (0..count).find(|i| here(s, *i))
    };
    let Some(index) = index else {
        // Its clip or effect is gone, or another sequence is shown.
        window.close();
        s.plugin_window = None;
        return false;
    };
    open.index = index;
    let still = news.open;
    if let Err(e) = apply(s, &open, news) {
        log::warn!("plug-in window: {e}");
    }
    if still && let Some((effect, t)) = at(s, open.clip, index) {
        window.show(&effect, t);
    }
    s.plugin_window = still.then_some(open);
    still
}

/// Everything between two rests of the mouse is one undo step.
fn apply(s: &mut Session, open: &OpenWindow, news: WindowNews) -> Result<()> {
    if news.edits.is_empty() && news.state.is_none() {
        return Ok(());
    }
    let Some((before, t)) = at(s, open.clip, open.index) else { return Ok(()) };
    // A window that only looked around says its state again.
    if news.edits.is_empty() && news.state.as_deref() == Some(plugins::state_of(&before)) {
        return Ok(());
    }
    let settled = news.state.is_some();
    let key = format!("plugInWindow:{}:{}", open.clip.0, open.index);
    s.edit_sequence_as("Change Effect Parameter", Some(&key), |q, _, _| {
        let (_, it) = q.find_item_mut(open.clip).ok_or(filmcraft_edit::EditError::NoItem(open.clip))?;
        let Some(e) = it.effects.get_mut(open.index) else { return Ok(()) };
        for (id, value) in news.edits {
            let Some(def) = e.def().and_then(|d| d.param(&id)) else { continue };
            let value = match def.default {
                ParamValue::Choice(_) => ParamValue::Choice(value.max(0.0).round() as u32),
                _ => ParamValue::Float(value),
            };
            e.params.entry(id).or_insert_with(|| Param::new(def.default.clone())).set_at(t, value);
        }
        if let Some(state) = news.state {
            e.params.insert(STATE.into(), Param::new(ParamValue::Text(state)));
        }
        Ok(())
    })?;
    if settled {
        s.history.merge_key = None;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use filmcraft_project::effect::{EffectDef, EffectKind, ParamDef, ParamKind};

    use super::*;

    #[derive(Default)]
    struct Fake {
        news: Mutex<WindowNews>,
        shown: Mutex<Vec<(f64, String)>>,
    }
    static FAKE: std::sync::LazyLock<Fake> = std::sync::LazyLock::new(Fake::default);
    struct Handle;

    impl plugins::PluginWindow for Handle {
        fn open(&self, _: &EffectInstance, _: Tick) -> std::result::Result<(), String> {
            FAKE.news.lock().unwrap().open = true;
            Ok(())
        }
        fn news(&self) -> WindowNews {
            let mut n = FAKE.news.lock().unwrap();
            let open = n.open;
            WindowNews { open, ..std::mem::replace(&mut *n, WindowNews { open, ..WindowNews::default() }) }
        }
        fn show(&self, e: &EffectInstance, t: Tick) {
            FAKE.shown.lock().unwrap().push((e.f64_at("p7", t), plugins::state_of(e).to_owned()));
        }
        fn close(&self) {
            FAKE.news.lock().unwrap().open = false;
        }
    }

    #[test]
    fn changes_in_the_window_become_one_undo_step() {
        let id = "vst3:test-window";
        let gain = ParamKind::Float { min: -36.0, max: 12.0, soft_min: -36.0, soft_max: 12.0, unit: " dB", decimals: 2 };
        filmcraft_project::effect::register_plugins(vec![EffectDef {
            id,
            name: "Test",
            kind: EffectKind::Audio,
            category: &["Audio Effects", "Plug-ins"],
            params: vec![ParamDef { id: "p7", label: "Gain", kind: gain, default: ParamValue::Float(0.0), animatable: true, group: None }],
            intrinsic: false,
            accelerated: false,
            float32: false,
            yuv: false,
        }]);
        plugins::set_window(Box::new(Handle));
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let seq = s.active_sequence().unwrap();
        let clip = seq.audio_tracks.iter().flat_map(|t| &t.items).next().unwrap().id;
        s.execute("effects.apply", json!({"clip": clip.0, "effect": id})).unwrap();
        let index = s.active_sequence().unwrap().find_item(clip).unwrap().1.effects.iter().position(|e| e.effect == id).unwrap();
        let ask = json!({"clip": clip.0, "effect": index});
        assert!(s.execute("effects.openPlugInWindow", ask.clone()).is_err(), "headless there is no window to be in");
        s.shows_windows = true;
        s.execute("effects.openPlugInWindow", ask).unwrap();
        let steps = s.history.undo.len();
        let now = |s: &Session| at(s, clip, index).map(|(e, t)| (e.f64_at("p7", t), plugins::state_of(&e).to_owned())).unwrap();
        for (value, state) in [(3.0, None), (6.0, Some("abc"))] {
            *FAKE.news.lock().unwrap() = WindowNews { open: true, edits: vec![("p7".into(), value)], state: state.map(Into::into) };
            assert!(pump(&mut s));
        }
        assert_eq!(now(&s), (6.0, "abc".into()));
        assert_eq!(s.history.undo.len(), steps + 1);
        s.execute("edit.undo", json!({})).unwrap();
        assert!(pump(&mut s));
        assert_eq!(FAKE.shown.lock().unwrap().last(), Some(&(0.0, String::new())), "the window follows undo");
        s.execute("effects.remove", json!({"clip": clip.0, "index": index})).unwrap();
        assert!(!pump(&mut s), "it closes with its effect");
        assert!(!FAKE.news.lock().unwrap().open);
    }
}
