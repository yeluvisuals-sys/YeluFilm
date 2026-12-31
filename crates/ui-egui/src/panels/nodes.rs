//! Color Nodes panel: the selected clip's colour as a row of steps, read from the start edge to the end edge. The
//! camera comes first (log footage is converted there), then one node per Color Grading effect, then the picture you
//! see. Nodes side by side stand under each other, between the same two arrows. The selected node's four main controls stand under the row; the Color Grading panel shows all of them.
//!
//! Automation ids: `nodes.camera`, `nodes.node.<n>`, `nodes.param.<id>`, `nodes.add`, `nodes.lut`, `nodes.enabled`, `nodes.beside`, `nodes.earlier`,
//! `nodes.later`, `nodes.mask`, `nodes.delete`, `nodes.saveLut`, `nodes.lutName`, `nodes.lutConfirm`, `nodes.copy`.

use craft::behavior::IconId;
use craft::theme::Variant;
use craft::ui::buttons::{Button, ToggleButton};
use craft::ui::contract::{Bind, Entry, Gap, Pad, Props as _, Scroll, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Shade, Text};
use craft::ui::form::Field;
use craft::ui::layout_components::{Grid, Row, Stack};
use craft::ui::pickers::Select;
use craft::ui::text::TextField;
use egui::Rect;
use filmcraft_project::{ClipId, ItemId, ItemKind, TrackItem};
use serde_json::{Value, json};

use super::lumetri::{Ramp, keyed_slider, node_index, selected};
use crate::FilmcraftApp;

/// The four main controls, side by side.
static QUARTERS: &[craft::behavior::ColumnWidth] = &[
    craft::behavior::ColumnWidth::fill(1.0),
    craft::behavior::ColumnWidth::fill(1.0),
    craft::behavior::ColumnWidth::fill(1.0),
    craft::behavior::ColumnWidth::fill(1.0),
];

/// What the LUT picker's rows do.
#[derive(Clone, Debug, PartialEq)]
enum LutChoice {
    Browse,
    Saved(String),
    Project(String),
}

pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect) {
    Stack::new().fill().pad(Pad::Regular).show_at(ui, rect, |ui, _| {
        let Some((clip, item)) = selected(app) else {
            craft::ui::notices::Notice::new(craft::theme::variant::Tone::Neutral, tl!("Select a clip in the timeline to change its colors."))
                .layout(craft::ui::notices::NoticeLayout::Centred)
                .sizing(Sizing::Fill)
                .show(ui);
            return;
        };
        Stack::new().fill().gap(Gap::Section).scroll(Scroll::vertical()).show(ui, |ui, _| {
            let picked = node_index(app, clip, &item);
            chain(app, ui, (clip, &item), picked);
            if let Some(index) = picked {
                controls(app, ui, (clip, &item), index);
            }
        });
    });
}

fn run(app: &mut FilmcraftApp, command: &str, params: Value) -> Option<Value> {
    match app.session.execute(command, params) {
        Ok(value) => Some(value),
        Err(error) => {
            app.ui.status = error.to_string();
            None
        }
    }
}

/// Camera, nodes and the buttons that add one, joined by arrows.
fn chain(app: &mut FilmcraftApp, ui: &mut egui::Ui, (clip, item): (ClipId, &TrackItem), picked: Option<usize>) {
    Row::new().fill_width().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        if camera(app, ui, item.item) {
            arrow(ui);
        }
        let mut number = 0;
        for step in filmcraft_engine::color_nodes::steps(&item.effects) {
            if let [index] = step[..] {
                number += 1;
                node_button(app, ui, (clip, item), index, number, picked);
            } else {
                Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
                    for &index in &step {
                        number += 1;
                        node_button(app, ui, (clip, item), index, number, picked);
                    }
                });
            }
            arrow(ui);
        }
        if Button::new(tl!("New node"))
            .icon(IconId::new("plus"))
            .tooltip(tl!("Adds a step after the selected one. Every step changes the picture a little more."))
            .automation_key("nodes.add")
            .show(ui)
            .clicked()
        {
            run(app, "color.addNode", json!({"clip": clip.0, "after": picked}));
        }
        lut_picker(app, ui, clip, picked);
    });
}

/// One node: pressing it selects it.
fn node_button(app: &mut FilmcraftApp, ui: &mut egui::Ui, (clip, item): (ClipId, &TrackItem), index: usize, number: usize, picked: Option<usize>) {
    let Some(node) = item.effects.get(index) else { return };
    let name = filmcraft_engine::color_nodes::node_name(&app.session.project, node).unwrap_or_else(|| tl!("Color").to_string());
    let shown = ToggleButton::new(format!("{number} · {name}"), Bind::given(picked == Some(index)))
        .icon(IconId::new(if node.enabled { "adjustments" } else { "eye_off" }))
        .automation_key(format!("nodes.node.{number}"))
        .show(ui);
    if shown.value().is_some() {
        run(app, "effects.select", json!({"clip": clip.0, "effect": index}));
    }
}

/// The way the picture goes, from one step to the next.
fn arrow(ui: &mut egui::Ui) {
    Text::new("›").shade(Shade::Muted).show(ui);
}

/// Which camera recorded the clip: a log recording is turned into normal colour before the first node. Returns whether
/// the clip has footage of its own to ask that of.
fn camera(app: &mut FilmcraftApp, ui: &mut egui::Ui, item: ItemId) -> bool {
    let Some(ItemKind::Media(media)) = app.session.project.item(item).map(|item| &item.kind) else { return false };
    if media.info.video.is_none() {
        return false;
    }
    let current = media.interpret.color_space.map_or("auto", |space| space.id());
    let mut entries = vec![Entry::new("auto", tl!("Normal picture").to_string()).key("camera.auto")];
    entries.extend(
        filmcraft_color::ColorSpace::ALL
            .into_iter()
            .filter(|space| space.is_log() || media.interpret.color_space == Some(*space))
            .map(|space| Entry::new(space.id(), space.label().to_string()).key(format!("camera.{}", space.id()))),
    );
    let label = tl!("Camera (log to Rec. 709)");
    let shown = Field::new(label)
        .sizing(Sizing::Content)
        .show(ui, |ui, _| Select::new(label.to_string(), Bind::given(current), &entries).automation_key("nodes.camera").show(ui));
    if let Some(space) = shown.inner.and_then(|output| output.value().copied()) {
        run(app, "clip.interpretFootage", json!({"items": [item.0], "colorSpace": space}));
    }
    true
}

/// My LUTs, the project's LUTs and a file browser: picking one adds it as a node.
fn lut_picker(app: &mut FilmcraftApp, ui: &mut egui::Ui, clip: ClipId, after: Option<usize>) {
    let saved = saved_names(app);
    let mut entries = vec![Entry::new(Some(LutChoice::Browse), tl!("Choose files…").to_string()).key("browse").stepped(false)];
    entries.extend(saved.iter().map(|name| Entry::new(Some(LutChoice::Saved(name.clone())), name.clone()).key(format!("saved.{name}"))));
    entries.extend(
        app.session
            .project
            .luts
            .iter()
            .filter(|lut| !saved.contains(&lut.name))
            .map(|lut| Entry::new(Some(LutChoice::Project(format!("lib:{}", lut.id))), lut.name.clone()).key(format!("project.{}", lut.id))),
    );
    let shown =
        Select::new(tl!("Add LUT").to_string(), Bind::given(None::<LutChoice>), &entries).placeholder(tl!("Add LUT")).automation_key("nodes.lut").show(ui);
    let Some(Some(choice)) = shown.value().cloned() else { return };
    match choice {
        LutChoice::Browse => app.pick_ui(craft::host::PickRequest::open_many("LUT").filter("LUT", &["cube", "3dl"]), |app, picked| {
            add_files(app, picked.paths().into_iter().map(|path| path.to_string_lossy().into_owned()).collect());
        }),
        LutChoice::Saved(name) => {
            run(app, "color.addNode", json!({"clip": clip.0, "after": after, "saved": name}));
        }
        LutChoice::Project(lut) => {
            run(app, "color.addNode", json!({"clip": clip.0, "after": after, "lut": lut}));
        }
    }
}

/// Keeps LUT files in My LUTs. A single one also becomes a node of the selected clip.
pub(crate) fn add_files(app: &mut FilmcraftApp, paths: Vec<String>) {
    let Some(added) = run(app, "lut.save", json!({"paths": paths})) else { return };
    let names: Vec<&str> = added["names"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let errors: Vec<&str> = added["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    app.ui.status = if errors.is_empty() { tlf!("Added to My LUTs: {names}", names = names.join(", ")) } else { errors.join("; ") };
    if let ([name], Some((clip, item))) = (names.as_slice(), selected(app)) {
        let after = node_index(app, clip, &item);
        run(app, "color.addNode", json!({"clip": clip.0, "after": after, "saved": name}));
    }
}

/// The selected node's main controls and what can be done with it.
fn controls(app: &mut FilmcraftApp, ui: &mut egui::Ui, (clip, item): (ClipId, &TrackItem), index: usize) {
    let Some(node) = item.effects.get(index) else { return };
    let time = super::effect_controls::effect_time_now(item, app.session.playhead(), app.session.sequence_rate());
    Grid::new(QUARTERS).gap(Gap::Section).show(ui, |ui, _| {
        for (id, label, ramp) in [
            ("exposure", tl!("Light"), None),
            ("contrast", tl!("Contrast"), None),
            ("temperature", tl!("Cold to warm"), Some(Ramp::Temp)),
            ("saturation", tl!("Colorful"), None),
        ] {
            Stack::new().fill_width().show(ui, |ui, _| {
                keyed_slider(ui, app, (node, time), (id, &format!("nodes.param.{id}")), label, ramp, (clip, index));
            });
        }
    });
    let steps = filmcraft_engine::color_nodes::steps(&item.effects);
    // one that stands beside others can always become a step of its own
    let alone_at = |step: Option<&Vec<usize>>| step.is_some_and(|step| step[..] == [index]);
    let target = json!({"clip": clip.0, "index": index});
    Row::new().fill_width().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        if ToggleButton::new(tl!("Node on"), Bind::given(node.enabled)).icon(IconId::new("eye")).automation_key("nodes.enabled").show(ui).value().is_some() {
            run(app, "effects.toggleEnabled", target.clone());
        }
        if Button::new(tl!("Node beside it"))
            .icon(IconId::new("plus"))
            .variant(Variant::GHOST)
            .tooltip(tl!(
                "Adds a node next to this one. Both get the same picture and what they change is added up, so one can do the sky and the other a face."
            ))
            .automation_key("nodes.beside")
            .show(ui)
            .clicked()
        {
            run(app, "color.addNode", json!({"clip": clip.0, "after": index, "beside": true}));
        }
        for (label, icon, key, by, on) in [
            (tl!("Earlier"), "chevron_left", "nodes.earlier", -1, !alone_at(steps.first())),
            (tl!("Later"), "chevron_right", "nodes.later", 1, !alone_at(steps.last())),
        ] {
            if Button::new(label).icon(IconId::new(icon)).variant(Variant::GHOST).enabled(on).automation_key(key).show(ui).clicked() {
                run(app, "color.moveNode", json!({"clip": clip.0, "index": index, "by": by}));
            }
        }
        if Button::new(tl!("Only a part"))
            .icon(IconId::new("square"))
            .variant(Variant::GHOST)
            .tooltip(tl!("Draws an oval on the picture: this node then only works inside it."))
            .automation_key("nodes.mask")
            .show(ui)
            .clicked()
        {
            run(app, "masks.add", json!({"clip": clip.0, "effect": index, "shape": "ellipse"}));
        }
        if Button::new(tl!("Delete node")).icon(IconId::new("trash")).variant(Variant::GHOST).automation_key("nodes.delete").show(ui).clicked() {
            run(app, "effects.remove", target.clone());
        }
        if Button::new(tl!("Use on all clips"))
            .icon(IconId::new("grid"))
            .variant(Variant::GHOST)
            .tooltip(tl!("Gives every video clip in this sequence these nodes, in place of its own. You can undo this."))
            .automation_key("nodes.copy")
            .show(ui)
            .clicked()
            && let Some(done) = run(app, "color.copyNodes", json!({"clip": clip.0}))
        {
            app.ui.status = tlf!("Used on {n} other clip(s)", n = done["clips"].as_array().map_or(0, Vec::len));
        }
        save_as_lut(app, ui, clip);
    });
}

/// The names of My LUTs.
fn saved_names(app: &mut FilmcraftApp) -> Vec<String> {
    app.session
        .execute("lut.saved", json!({}))
        .ok()
        .and_then(|v| Some(v["luts"].as_array()?.iter().filter_map(|lut| Some(lut["name"].as_str()?.to_string())).collect()))
        .unwrap_or_default()
}

/// A name no saved LUT has yet, so saving takes one press.
fn free_lut_name(app: &mut FilmcraftApp) -> String {
    let taken = saved_names(app);
    (taken.len() + 1..).map(|n| tlf!("My LUT {n}", n = n)).find(|name| !taken.iter().any(|t| t.eq_ignore_ascii_case(name))).unwrap_or_default()
}

/// Keeps the clip's nodes as a LUT of one's own: a name, then Save.
fn save_as_lut(app: &mut FilmcraftApp, ui: &mut egui::Ui, clip: ClipId) {
    let Some(mut name) = app.ui.lumetri.lut_name.take() else {
        if Button::new(tl!("Save as my LUT")).icon(IconId::new("star")).variant(Variant::GHOST).automation_key("nodes.saveLut").show(ui).clicked() {
            app.ui.lumetri.lut_name = Some(free_lut_name(app));
        }
        return;
    };
    TextField::new(tl!("Name of your LUT"), Bind::bound(&mut name)).placeholder(tl!("Name of your LUT")).automation_key("nodes.lutName").show(ui);
    let ready = !name.trim().is_empty();
    let save = Button::new(tl!("Save LUT")).enabled(ready).automation_key("nodes.lutConfirm").show(ui).clicked();
    let cancel = Button::new(tl!("Cancel")).variant(Variant::GHOST).automation_key("nodes.lutCancel").show(ui).clicked();
    if save && let Some(made) = run(app, "lut.saveGrade", json!({"clip": clip.0, "name": name})) {
        let left: Vec<&str> = made["leftOut"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        app.ui.status = tlf!("Saved in My LUTs: {name}", name = made["name"].as_str().unwrap_or_default());
        if !left.is_empty() {
            // a LUT only maps colours: say what of the look it can't hold
            app.ui.status = tlf!("{saved}. Not in the LUT: {parts}", saved = app.ui.status, parts = left.join(", "));
        }
    } else if !cancel {
        app.ui.lumetri.lut_name = Some(name);
    }
}
