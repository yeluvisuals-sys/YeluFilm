//! Colour nodes and the user's own LUTs.
//!
//! A clip's nodes are its Color Grading effects in order: the picture runs through them from first to last, so every
//! node renders, keyframes, masks and saves as the effect it is. Nodes with the same `group` number stand side by side:
//! together they are one step, and what each changes is added up. The commands here add, order, name and copy them.
//! Switching a node on or off, resetting it or deleting it are the `effects.*` commands with its `index`.
//!
//! My LUTs is the folder `<data dir>/LUTs`: `.cube` and `.3dl` files offered in every project. A LUT that is used is
//! copied into the project, so the project keeps working on another computer.

use std::path::{Path, PathBuf};

use filmcraft_color::{Lut, LutFormat};
use filmcraft_project::{ClipId, EffectInstance, ParamValue, TrackKind, find_effect};
use serde_json::{Value, json};

use crate::color::{import_lut, lumetri_clip};
use crate::commands::{bad, clip_p, str_p};
use crate::{EffectSel, Result, Session};

const NODE: &str = "lumetri";
const FOLDER: &str = "LUTs";
const MAX_NAME: usize = 80;

fn folder(s: &Session, cmd: &str) -> Result<PathBuf> {
    s.presets.data_dir().map(|dir| dir.join(FOLDER)).ok_or_else(|| bad(cmd, "there is no folder for your own LUTs in this session"))
}

/// The LUT files of `dir` by name, in name order.
fn files(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && LutFormat::from_path(&path.to_string_lossy()).is_some())
        .filter_map(|path| Some((path.file_stem()?.to_string_lossy().into_owned(), path)))
        .collect();
    found.sort_by_key(|(name, _)| name.to_lowercase());
    found
}

/// `name` as a file name every system takes.
fn file_name(name: &str) -> Option<String> {
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(MAX_NAME).collect();
    let clean = clean.trim().trim_matches('.').trim();
    (!clean.is_empty()).then(|| clean.to_string())
}

/// A path in `dir` for `name` that no file has yet: "Warm", then "Warm 2".
fn free_path(dir: &Path, name: &str, extension: &str) -> (String, PathBuf) {
    let taken: Vec<String> = files(dir).into_iter().map(|(name, _)| name.to_lowercase()).collect();
    let mut free = name.to_string();
    let mut n = 2u32;
    while taken.contains(&free.to_lowercase()) {
        free = format!("{name} {n}");
        n = n.saturating_add(1);
    }
    let path = dir.join(format!("{free}.{extension}"));
    (free, path)
}

pub(crate) fn saved(s: &mut Session, _: &Value) -> Result<Value> {
    let Some(dir) = s.presets.data_dir().map(|dir| dir.join(FOLDER)) else { return Ok(json!({"luts": []})) };
    let luts: Vec<Value> = files(&dir).into_iter().map(|(name, path)| json!({"name": name, "path": path.to_string_lossy()})).collect();
    Ok(json!({"folder": dir.to_string_lossy(), "luts": luts}))
}

/// Copies LUT files into My LUTs. A file that is no LUT is named in `errors` and the others are still added.
pub(crate) fn save(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "lut.save";
    let paths: Vec<String> =
        p.get("paths").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
    if paths.is_empty() {
        return Err(bad(CMD, "need `paths`"));
    }
    let dir = folder(s, CMD)?;
    std::fs::create_dir_all(&dir).map_err(|e| bad(CMD, format!("{}: {e}", dir.display())))?;
    let (mut names, mut errors) = (Vec::new(), Vec::new());
    for path in &paths {
        match save_one(&dir, path) {
            Ok(name) => names.push(name),
            Err(error) => errors.push(format!("{path}: {error}")),
        }
    }
    if names.is_empty() {
        return Err(bad(CMD, errors.join("; ")));
    }
    Ok(json!({"names": names, "errors": errors}))
}

fn save_one(dir: &Path, path: &str) -> std::result::Result<String, String> {
    let format = LutFormat::from_path(path).ok_or("expected a .cube or .3dl file")?;
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > filmcraft_project::MAX_LUT_TEXT_BYTES as u64 {
        return Err("the file is too large for a LUT".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    Lut::parse(&text, Some(format)).map_err(|e| e.to_string())?;
    // the same LUT again keeps the one there is
    if let Some((name, _)) = files(dir).into_iter().find(|(_, file)| std::fs::read_to_string(file).is_ok_and(|have| have == text)) {
        return Ok(name);
    }
    let stem = Path::new(path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (name, target) = free_path(dir, &file_name(&stem).unwrap_or_else(|| "LUT".into()), format.extension());
    std::fs::write(&target, text).map_err(|e| e.to_string())?;
    Ok(name)
}

/// Saves the clip's whole grade, every node of it, as a LUT of the user's own.
pub(crate) fn save_grade(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "lut.saveGrade";
    let name = str_p(p, "name").and_then(file_name).ok_or_else(|| bad(CMD, "need a `name`"))?;
    let dir = folder(s, CMD)?;
    std::fs::create_dir_all(&dir).map_err(|e| bad(CMD, format!("{}: {e}", dir.display())))?;
    let (name, path) = free_path(&dir, &name, LutFormat::Cube.extension());
    let made = s.execute("lumetri.exportCube", json!({"clip": p.get("clip").cloned().unwrap_or(Value::Null), "path": path.to_string_lossy()}))?;
    Ok(json!({"name": name, "path": made["path"], "leftOut": made["leftOut"]}))
}

fn saved_path(s: &Session, name: &str, cmd: &str) -> Result<PathBuf> {
    let dir = folder(s, cmd)?;
    files(&dir).into_iter().find(|(have, _)| have == name).map(|(_, path)| path).ok_or_else(|| bad(cmd, format!("no LUT `{name}` in My LUTs")))
}

pub(crate) fn delete_saved(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "lut.deleteSaved";
    let path = saved_path(s, str_p(p, "name").ok_or_else(|| bad(CMD, "need `name`"))?, CMD)?;
    std::fs::remove_file(&path).map_err(|e| bad(CMD, format!("{}: {e}", path.display())))?;
    Ok(Value::Null)
}

/// What a node is called: its own name, else its LUT's.
pub fn node_name(project: &filmcraft_project::Project, node: &EffectInstance) -> Option<String> {
    let lut = |id: &str| match node.param(id).map(|p| &p.value) {
        Some(ParamValue::Text(lut)) if !lut.is_empty() => Some(filmcraft_render::luts::label(Some(project), lut)),
        _ => None,
    };
    node.label.clone().or_else(|| lut("look_lut")).or_else(|| lut("input_lut"))
}

/// The nodes of a clip by their place in its effects, one list for each step: nodes side by side are one step.
pub fn steps(effects: &[EffectInstance]) -> Vec<Vec<usize>> {
    let nodes = effects.chunk_by(|a, b| a.beside(b)).scan(0, |at, step| {
        let first = *at;
        *at += step.len();
        Some((first, step))
    });
    nodes.filter(|(_, step)| step.first().is_some_and(|e| e.effect == NODE)).map(|(first, step)| (first..first + step.len()).collect()).collect()
}

/// The video clip a command is about: `clip`, else the first selected one.
fn target(s: &Session, p: &Value, cmd: &str) -> Result<ClipId> {
    let seq = s.active_sequence().ok_or_else(|| bad(cmd, "no active sequence"))?;
    let video = |c: &ClipId| seq.find_item(*c).is_some_and(|(t, _)| seq.track(t).is_some_and(|t| t.kind == TrackKind::Video));
    match clip_p(p, "clip") {
        Some(clip) => Some(clip).filter(video).ok_or_else(|| bad(cmd, "not a video clip")),
        None => s.state.selection.iter().copied().find(video).ok_or_else(|| bad(cmd, "select a video clip")),
    }
}

pub(crate) fn nodes(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = target(s, p, "color.nodes")?;
    let list: Vec<Value> = s
        .active_sequence()
        .and_then(|q| q.find_item(clip))
        .map(|(_, it)| {
            let node = |step: usize, i: usize| {
                it.effects.get(i).map(|e| json!({"index": i, "name": node_name(&s.project, e), "enabled": e.enabled, "masks": e.masks.len(), "step": step}))
            };
            steps(&it.effects).into_iter().enumerate().flat_map(|(n, step)| step.into_iter().filter_map(move |i| node(n, i))).collect()
        })
        .unwrap_or_default();
    Ok(json!({"clip": clip.0, "nodes": list}))
}

pub(crate) fn add(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "color.addNode";
    let clip = target(s, p, CMD)?;
    let after = p.get("after").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
    let path = match (str_p(p, "saved"), str_p(p, "path")) {
        (Some(name), _) => Some(saved_path(s, name, CMD)?.to_string_lossy().into_owned()),
        (None, path) => path.map(str::to_string),
    };
    let beside = p.get("beside").and_then(Value::as_bool).unwrap_or(false);
    let label = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(MAX_NAME).collect::<String>());
    let given = str_p(p, "lut").unwrap_or_default().to_string();
    if !given.is_empty() && filmcraft_render::luts::resolve(Some(&s.project), &given).is_none() {
        return Err(bad(CMD, format!("unknown LUT `{given}`")));
    }
    let mut node = find_effect(NODE).ok_or_else(|| bad(CMD, "no Color Grading"))?.instance();
    node.label = label;
    let index = s.edit_group("Add Color Node", |s| {
        let lut = match &path {
            Some(path) => format!("lib:{}", import_lut(s, path, None)?.0),
            None => given,
        };
        if let Some(look) = node.params.get_mut("look_lut") {
            look.value = ParamValue::Text(lut);
        }
        s.edit_sequence("Add Color Node", |q, _, _| {
            let (_, it) = q.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
            let last = it.effects.iter().rposition(|e| e.effect == NODE);
            let after = after.filter(|i| it.effects.get(*i).is_some_and(|e| e.effect == NODE)).or(last);
            let free = it.effects.iter().filter_map(|e| e.group).max().map_or(1, |n| n.wrapping_add(1));
            let mut node = node;
            let at = match after {
                Some(i) if beside => {
                    node.group = it.effects.get_mut(i).map(|e| *e.group.get_or_insert(free));
                    i + 1
                }
                // a next step comes after everything that stands side by side
                Some(i) => steps(&it.effects).iter().find(|step| step.contains(&i)).and_then(|step| step.last()).map_or(i, |last| *last) + 1,
                None => it.effects.len(),
            };
            it.effects.insert(at, node);
            Ok(at)
        })
    })?;
    select(s, clip, index);
    Ok(json!({"clip": clip.0, "index": index}))
}

/// Selects a node, so the Color Grading panel and the monitor's mask handles work on it.
fn select(s: &mut Session, clip: ClipId, index: usize) {
    s.state.selected_effect = s.active_sequence().and_then(|q| q.find_item(clip)).and_then(|(_, it)| EffectSel::of(clip, &it.effects, index));
    s.state.selected_mask = None;
}

fn given_node(s: &mut Session, p: &Value, cmd: &str) -> Result<(ClipId, usize)> {
    if clip_p(p, "clip").is_none() || p.get("index").is_none_or(Value::is_null) {
        return Err(bad(cmd, "need `clip` and `index`"));
    }
    lumetri_clip(s, p, cmd)
}

/// Moves a node one step. One that stands beside others becomes a step of its own, before or after them; any other
/// changes places with the whole next step. Returns where it is now, or `None` when there is nothing on that side.
fn shift_node(effects: &mut Vec<EffectInstance>, index: usize, back: bool) -> Option<usize> {
    let steps = steps(effects);
    let own = steps.iter().position(|step| step.contains(&index))?;
    if steps[own].len() > 1 {
        let to = if back { *steps[own].first()? } else { *steps[own].last()? };
        let mut node = effects.remove(index);
        node.group = None;
        effects.insert(to, node);
        return Some(to);
    }
    let other = steps.get(if back { own.checked_sub(1)? } else { own + 1 })?;
    let (first, last) = (*other.first()?, *other.last()?);
    if other.len() == 1 {
        // effects between the two stay where they are
        effects.swap(index, first);
        return Some(first);
    }
    let node = effects.remove(index);
    let to = if back { first } else { last };
    effects.insert(to, node);
    Some(to)
}

pub(crate) fn shift(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "color.moveNode";
    let (clip, index) = given_node(s, p, CMD)?;
    let back = match p.get("by").and_then(Value::as_i64) {
        Some(-1) => true,
        Some(1) => false,
        _ => return Err(bad(CMD, "`by` must be -1 or 1")),
    };
    let to = s.edit_sequence("Move Color Node", |q, _, _| {
        let (_, it) = q.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        Ok(shift_node(&mut it.effects, index, back))
    })?;
    let to = to.ok_or_else(|| bad(CMD, "the node is already at that end"))?;
    select(s, clip, to);
    Ok(json!({"clip": clip.0, "index": to}))
}

pub(crate) fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "color.renameNode";
    let (clip, index) = given_node(s, p, CMD)?;
    let name = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(MAX_NAME).collect::<String>());
    s.edit_sequence("Rename Color Node", |q, _, _| {
        let (_, it) = q.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        if let Some(node) = it.effects.get_mut(index) {
            node.label = name;
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Gives other clips this clip's nodes in place of their own. Clips on locked tracks are left alone.
pub(crate) fn copy(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "color.copyNodes";
    let clip = target(s, p, CMD)?;
    let only: Option<Vec<u64>> = p.get("clips").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).collect());
    let nodes: Vec<EffectInstance> = s
        .active_sequence()
        .and_then(|q| q.find_item(clip))
        .map(|(_, it)| it.effects.iter().filter(|e| e.effect == NODE).cloned().collect())
        .unwrap_or_default();
    if nodes.is_empty() {
        return Err(bad(CMD, "the clip has no color nodes to copy"));
    }
    let changed = s.edit_sequence("Use Grade on Other Clips", |q, _, _| {
        let mut changed = Vec::new();
        for track in q.all_tracks_mut().filter(|t| t.kind == TrackKind::Video && !t.locked) {
            for it in track.items.iter_mut().filter(|it| it.id != clip && only.as_ref().is_none_or(|ids| ids.contains(&it.id.0))) {
                let at = it.effects.iter().position(|e| e.effect == NODE).unwrap_or(it.effects.len());
                it.effects.retain(|e| e.effect != NODE);
                it.effects.splice(at..at, nodes.iter().cloned());
                changed.push(it.id.0);
            }
        }
        Ok(changed)
    })?;
    Ok(json!({"clips": changed}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(v: &Value) -> usize {
        v["index"].as_u64().unwrap() as usize
    }

    #[test]
    fn nodes_side_by_side_are_one_step_and_moving_one_takes_it_out() {
        let node = |name: &str, group| {
            let mut e = find_effect(NODE).unwrap().instance();
            (e.label, e.group) = (Some(name.into()), group);
            e
        };
        let shown = |effects: &[EffectInstance]| -> String {
            let step = |step: &Vec<usize>| step.iter().map(|i| effects[*i].label.clone().unwrap()).collect::<Vec<_>>().join("+");
            steps(effects).iter().map(step).collect::<Vec<_>>().join(" ")
        };
        let row = || vec![node("a", None), node("b", Some(1)), node("c", Some(1)), node("d", None)];
        for (index, back, after) in [
            (0, true, None),
            (0, false, Some("b+c a d")),
            (3, true, Some("a d b+c")),
            (2, true, Some("a c b d")),
            (1, false, Some("a c b d")),
            (3, false, None),
        ] {
            let mut effects = row();
            let to = shift_node(&mut effects, index, back);
            assert_eq!(to.is_some(), after.is_some(), "{index} {back}");
            assert_eq!(shown(&effects), after.unwrap_or("a b+c d"), "{index} {back}");
            assert_eq!(effects[to.unwrap_or(index)].label, row()[index].label);
        }
        let mut effects = row();
        effects.remove(1);
        assert_eq!(shown(&effects), "a c d", "the one that is left is a step of its own");
    }

    #[test]
    fn a_node_can_be_added_beside_another_and_a_next_one_comes_after_both() {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let clip = s.active_sequence().unwrap().video_tracks[0].item_at(s.playhead()).unwrap().id;
        let a = s.execute("color.addNode", json!({"clip": clip.0, "name": "A"})).unwrap();
        s.execute("color.addNode", json!({"clip": clip.0, "name": "B", "after": index(&a), "beside": true})).unwrap();
        s.execute("color.addNode", json!({"clip": clip.0, "name": "C", "after": index(&a)})).unwrap();
        let list = s.execute("color.nodes", json!({"clip": clip.0})).unwrap()["nodes"].clone();
        let last: Vec<(Value, u64)> = list.as_array().unwrap().iter().rev().take(3).map(|n| (n["name"].clone(), n["step"].as_u64().unwrap())).collect();
        let step = last[0].1;
        assert_eq!(last, [(json!("C"), step), (json!("B"), step - 1), (json!("A"), step - 1)]);
    }

    #[test]
    fn nodes_run_in_order_and_a_saved_grade_comes_back_as_a_lut_on_every_clip() {
        let mut s = Session::default();
        let dir = std::env::temp_dir().join(format!("yelufilm-nodes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        s.presets.set_dir(&dir);
        s.execute("file.openDemoProject", json!({})).unwrap();
        let clip = s.active_sequence().unwrap().video_tracks[0].item_at(s.playhead()).unwrap().id;
        let names = |s: &mut Session| -> Vec<Value> {
            s.execute("color.nodes", json!({"clip": clip.0})).unwrap()["nodes"].as_array().unwrap().iter().map(|n| n["name"].clone()).collect()
        };
        let before = names(&mut s).len();
        let a = s.execute("color.addNode", json!({"clip": clip.0, "name": "A"})).unwrap();
        let b = s.execute("color.addNode", json!({"clip": clip.0, "name": "B", "after": index(&a)})).unwrap();
        assert_eq!(names(&mut s)[before..], [json!("A"), json!("B")]);
        s.execute("color.moveNode", json!({"clip": clip.0, "index": index(&b), "by": -1})).unwrap();
        assert_eq!(names(&mut s)[before..], [json!("B"), json!("A")]);
        assert!(s.execute("color.moveNode", json!({"clip": clip.0, "index": index(&b), "by": 1})).is_err(), "A is the last node");

        s.execute("effects.setParam", json!({"clip": clip.0, "effect": index(&a), "param": "exposure", "value": 1.0})).unwrap();
        let first = s.execute("lut.saveGrade", json!({"clip": clip.0, "name": "Warm/zacht"})).unwrap();
        let second = s.execute("lut.saveGrade", json!({"clip": clip.0, "name": "Warm/zacht"})).unwrap();
        assert_ne!(first["name"], second["name"], "a LUT of the same name is not overwritten");
        assert_eq!(s.execute("lut.saved", json!({})).unwrap()["luts"].as_array().unwrap().len(), 2);
        s.execute("color.addNode", json!({"clip": clip.0, "saved": first["name"]})).unwrap();
        assert_eq!(names(&mut s).last(), Some(&first["name"]), "the node is called after its LUT");

        let expected = names(&mut s);
        let done = s.execute("color.copyNodes", json!({"clip": clip.0})).unwrap();
        let other = done["clips"][0].as_u64().unwrap();
        let copied = s.execute("color.nodes", json!({"clip": other})).unwrap();
        assert_eq!(copied["nodes"].as_array().unwrap().iter().map(|n| n["name"].clone()).collect::<Vec<_>>(), expected);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
