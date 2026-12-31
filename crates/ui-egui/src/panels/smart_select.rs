//! Smart Selection panel: one press selects a person, the sky or a clicked thing in the video, for the whole clip, and
//! uses the selection at once (cut out, blur the background, other colours, the rest in black and white). Under it, a
//! title or sticker is made to follow something in the picture.
//!
//! Automation ids: `smart.use.<use>`, `smart.<what>` (`person`, `sky`, `object`, `plants`, `water`, `buildings`),
//! `smart.more`, `smart.less`, `smart.remove`, `smart.param.<id>`, `smart.working`, `smart.follow`, `smart.unfollow`,
//! `smart.pointing`.

use craft::behavior::{CancelReason, Cursor, IconId, PaintedCursor};
use craft::theme::Variant;
use craft::theme::variant::Tone;
use craft::ui::buttons::{Button, ToggleButton};
use craft::ui::contract::{Bind, Gap, Pad, Politeness, Props as _, Scroll, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Divider, Progress, Text};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::notices::{Notice, NoticeAction, NoticeLayout};
use craft::ui::primitives::Draw;
use craft_ui::canvas::{CanvasTool, ToolAction, ToolContext, ToolKey, ToolPath, ToolPointer};
use egui::Rect;
use filmcraft_engine::masks::MaskSel;
use filmcraft_project::{ClipId, ItemKind, TrackItem};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

use super::lumetri::{Ramp, keyed_slider, selected};
use crate::FilmcraftApp;

/// The panel's own state (`app.smart`).
#[derive(Default)]
pub struct SmartState {
    /// What happens with the next selection; the first choice when empty.
    using: Option<&'static str>,
    /// The person is asked to click in the Program monitor.
    pointing: Option<Pointing>,
    /// The job started last, until it has ended.
    job: Option<u64>,
    /// Why the last press did not work.
    problem: Option<String>,
}

/// A click in the picture that is being waited for.
struct Pointing {
    /// The command that takes the point as `at`, and the rest of its parameters.
    command: &'static str,
    params: Value,
    tool: PointTool,
    /// Take the keyboard focus once, so Escape and Enter work.
    focus: bool,
}

/// Reports where the Program picture is clicked. Enter takes the middle of the picture, Escape gives up.
#[derive(Default)]
struct PointTool {
    at: Option<[f64; 2]>,
    centre: bool,
    dismissed: bool,
}

impl CanvasTool for PointTool {
    fn press(&mut self, _: &ToolPointer, _: &mut ToolContext<'_>) -> ToolAction {
        ToolAction::Claimed
    }
    fn drag(&mut self, _: &ToolPointer, _: &mut ToolContext<'_>) {}
    fn release(&mut self, pointer: &ToolPointer, cx: &mut ToolContext<'_>) {
        let Some(space) = cx.space() else { return };
        let point = space.view.to_doc(pointer.pos);
        self.at = Some([point.x, point.y]);
        cx.request_repaint();
    }
    fn cancel(&mut self, reason: CancelReason, _: &mut ToolContext<'_>) {
        self.dismissed = reason == CancelReason::Escape;
    }
    fn key(&mut self, key: &ToolKey, _: &mut ToolContext<'_>) -> bool {
        match key {
            ToolKey::Submit => self.centre = true,
            ToolKey::Cancel => self.dismissed = true,
            _ => return false,
        }
        true
    }
    fn paint(&self, _: &Draw<'_>, _: &ToolContext<'_>) {}
    fn cursor(&self, _: &ToolContext<'_>) -> Cursor {
        PaintedCursor::Crosshair.into()
    }
    fn command_form(&self) -> ToolPath {
        ToolPath::Command("masks.smartSelect and motion.follow with `at`")
    }
}

/// Stops waiting for a click.
pub(crate) fn stop_pointing(app: &mut FilmcraftApp) {
    app.smart.pointing = None;
}

/// Whether a click in the Program monitor belongs to this panel.
pub(crate) fn is_pointing(app: &FilmcraftApp) -> bool {
    app.smart.pointing.is_some()
}

/// Whether the canvas should take the keyboard focus for the tool, once.
pub(crate) fn take_focus(app: &mut FilmcraftApp) -> bool {
    app.smart.pointing.as_mut().is_some_and(|p| std::mem::take(&mut p.focus))
}

pub(crate) fn tool(app: &mut FilmcraftApp) -> Option<&mut dyn CanvasTool> {
    app.smart.pointing.as_mut().map(|p| &mut p.tool as &mut dyn CanvasTool)
}

/// Runs the waiting command with the clicked point.
pub(crate) fn finish(app: &mut FilmcraftApp) {
    let Some(pointing) = &app.smart.pointing else { return };
    if pointing.tool.dismissed {
        app.smart.pointing = None;
        return;
    }
    let Some(settings) = app.session.active_sequence().map(|q| q.settings.clone()) else { return };
    let (w, h) = (f64::from(settings.width), f64::from(settings.height));
    // the canvas's document is in square pixels, the commands take the sequence's
    let aspect = crate::panels::monitor_view::pixel_aspect(app, crate::panels::monitor::Which::Program);
    let point = match (pointing.tool.centre, pointing.tool.at) {
        (true, _) => [w / 2.0, h / 2.0],
        (false, Some([x, y])) => [x / aspect, y],
        (false, None) => return,
    };
    if !(0.0..w).contains(&point[0]) || !(0.0..h).contains(&point[1]) {
        // beside the picture: keep waiting
        if let Some(p) = app.smart.pointing.as_mut() {
            p.tool.at = None;
        }
        return;
    }
    let Some(Pointing { command, mut params, .. }) = app.smart.pointing.take() else { return };
    params["at"] = json!(point);
    run(app, command, params);
}

fn point(app: &mut FilmcraftApp, command: &'static str, params: Value) {
    // one tool at a time waits for a click in the picture
    app.steady_point = None;
    app.smart.pointing = Some(Pointing { command, params, tool: PointTool::default(), focus: true });
}

fn run(app: &mut FilmcraftApp, command: &str, params: Value) {
    app.smart.problem = None;
    match app.session.execute(command, params) {
        Ok(done) => {
            if let Some(job) = done["job"].as_u64() {
                app.smart.job = Some(job);
            }
        }
        // the person pressed a button: the reason alone, without the command's name
        Err(filmcraft_engine::EngineError::BadParams { msg, .. }) => app.smart.problem = Some(crate::i18n::t(&msg).to_string()),
        Err(error) => app.smart.problem = Some(error.to_string()),
    }
}

/// Why the last press did not work, in the panel itself: the command's own answer or the job's.
fn problem(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    if let Some(job) = app.smart.job.and_then(|id| app.session.jobs.iter().find(|j| j.id == id)).filter(|j| j.progress.finished.load(Ordering::Acquire)) {
        let result = job.result.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(Err(reason)) = result.as_ref().filter(|r| !matches!(r, Err(e) if e == "stopped")) {
            app.smart.problem = Some(crate::i18n::t(reason).to_string());
        }
        app.smart.job = None;
    }
    if let Some(text) = &app.smart.problem {
        Notice::new(Tone::Warn, text.clone()).layout(NoticeLayout::Inline).announce(Politeness::Polite).automation_key("smart.problem").show(ui);
    }
}

/// The selected smart selection: its mask and its clip.
fn current(app: &FilmcraftApp) -> Option<(MaskSel, TrackItem)> {
    let sel = app.session.state.selected_mask?;
    let (_, item) = app.session.active_sequence()?.find_item(sel.clip)?;
    item.effects.get(sel.effect)?.masks.get(sel.mask)?.matte.as_ref()?;
    Some((sel, item.clone()))
}

pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect) {
    Stack::new().fill().pad(Pad::Regular).show_at(ui, rect, |ui, _| {
        if app.session.active_sequence().is_none() {
            Notice::new(Tone::Neutral, tl!("Put a video on the timeline first.")).layout(NoticeLayout::Centred).sizing(Sizing::Fill).show(ui);
            return;
        }
        Stack::new().fill().gap(Gap::Section).scroll(Scroll::vertical()).show(ui, |ui, _| {
            working(app, ui);
            problem(app, ui);
            if is_pointing(app) {
                waiting(app, ui);
                return;
            }
            selecting(app, ui);
            Divider::horizontal().show(ui);
            following(app, ui);
        });
    });
}

/// "Click in the picture", with a way back.
fn waiting(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let shown = Notice::new(Tone::Neutral, tl!("Click on it in the picture. Press Enter for the middle of the picture."))
        .layout(NoticeLayout::Inline)
        .announce(Politeness::Polite)
        .action(NoticeAction::new(tl!("Cancel")).part("cancel"))
        .automation_key("smart.pointing")
        .show(ui);
    if shown.action == Some(0) {
        app.smart.pointing = None;
    }
}

/// How far the running work is, with Stop: what is done stays.
fn working(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let selecting = app.session.select_jobs.iter().map(|j| (j.job, true));
    let following = app.session.follow_jobs.iter().map(|j| (j.job, false));
    let jobs: Vec<(u64, bool)> = selecting.chain(following).collect();
    for (id, selecting) in jobs {
        let Some(job) = app.session.jobs.iter().find(|j| j.id == id) else { continue };
        let (done, total) = (job.progress.done.load(Ordering::Relaxed), job.progress.total.load(Ordering::Relaxed));
        let fraction = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
        let stopping = job.progress.cancel.load(Ordering::Relaxed);
        let text = if selecting { tl!("Selecting it in the whole clip. You can keep working.") } else { tl!("Learning how it moves. You can keep working.") };
        let shown = Notice::new(Tone::Neutral, text)
            .layout(NoticeLayout::Inline)
            .title(tlf!("{percent}% done", percent = (fraction * 100.0).round()))
            .content(Progress::new(fraction).automation_key("smart.progress"), |_| {})
            .action(NoticeAction::new(if stopping { tl!("Stopping…") } else { tl!("Stop") }).enabled(!stopping).part("stop"))
            .automation_key("smart.working")
            .show(ui);
        if shown.action == Some(0) {
            run(app, "jobs.cancel", json!({"job": id}));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
}

fn selecting(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    const USES: [&str; 4] = ["cutout", "blur", "color", "gray"];
    let using = app.smart.using.unwrap_or(USES[0]);
    Text::new(tl!("1. What do you want to do?")).show(ui);
    Row::new().fill_width().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        for id in USES {
            let (label, tip) = match id {
                "cutout" => (tl!("Cut out"), tl!("Only what you select stays visible, without a green screen.")),
                "blur" => (tl!("Blur background"), tl!("Everything you don't select becomes blurry.")),
                "color" => (tl!("Change color"), tl!("Changes the colors of only what you select.")),
                _ => (tl!("Rest black and white"), tl!("Only what you select keeps its color.")),
            };
            let shown = ToggleButton::new(label, Bind::given(using == id)).tooltip(tip).automation_key(format!("smart.use.{id}")).show(ui);
            if shown.value().is_some() {
                app.smart.using = Some(id);
            }
        }
    });
    Text::new(tl!("2. What do you want to select?")).show(ui);
    Row::new().fill_width().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        for (what, label) in [("person", tl!("Person")), ("sky", tl!("Sky"))] {
            if Button::new(label).automation_key(format!("smart.{what}")).show(ui).clicked() {
                run(app, "masks.smartSelect", json!({"what": what, "use": using}));
            }
        }
        if Button::new(tl!("Click an object"))
            .icon(IconId::new("mouse_pointer_2"))
            .tooltip(tl!("Then click on anything in the picture: an animal, a car, a logo."))
            .automation_key("smart.object")
            .show(ui)
            .clicked()
        {
            point(app, "masks.smartSelect", json!({"what": "object", "use": using}));
        }
    });
    Row::new().fill_width().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        for (what, label) in [("plants", tl!("Plants")), ("water", tl!("Water")), ("buildings", tl!("Buildings"))] {
            if Button::new(label).variant(Variant::GHOST).automation_key(format!("smart.{what}")).show(ui).clicked() {
                run(app, "masks.smartSelect", json!({"what": what, "use": using}));
            }
        }
    });
    if let Some((sel, item)) = current(app) {
        refining(app, ui, sel, &item);
    }
}

/// What can be done with the selection that is there: more, less, how strong, away.
fn refining(app: &mut FilmcraftApp, ui: &mut egui::Ui, sel: MaskSel, item: &TrackItem) {
    let Some(effect) = item.effects.get(sel.effect) else { return };
    // one selection at a time per clip: the next one waits for this one
    let free = !app.session.select_jobs.iter().any(|j| j.clip == sel.clip);
    Text::new(tl!("3. Not quite right?")).show(ui);
    Row::new().fill_width().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        for (mode, key, label, icon) in
            [("add", "smart.more", tl!("Add something"), Some("plus")), ("subtract", "smart.less", tl!("Take something away"), None)]
        {
            let mut button = Button::new(label).enabled(free).automation_key(key);
            if let Some(icon) = icon {
                button = button.icon(IconId::new(icon));
            }
            if button.show(ui).clicked() {
                point(app, "masks.smartSelect", json!({"clip": sel.clip.0, "what": "object", "effect": sel.effect, "mode": mode}));
            }
        }
        if Button::new(tl!("Remove selection")).icon(IconId::new("trash")).variant(Variant::GHOST).automation_key("smart.remove").show(ui).clicked() {
            remove(app, sel, item);
        }
    });
    let time = super::effect_controls::effect_time_now(item, app.session.playhead(), app.session.sequence_rate());
    let sliders: &[(&str, &str, Option<Ramp>)] = match effect.effect.as_str() {
        "gaussian_blur" => &[("blurriness", tl!("How blurry"), None)],
        "lumetri" => &[
            ("exposure", tl!("Light"), None),
            ("contrast", tl!("Contrast"), None),
            ("temperature", tl!("Cold to warm"), Some(Ramp::Temp)),
            ("saturation", tl!("Colorful"), None),
        ],
        _ => &[],
    };
    for (id, label, ramp) in sliders {
        keyed_slider(ui, app, (effect, time), (id, &format!("smart.param.{id}")), label, *ramp, (sel.clip, sel.effect));
    }
}

/// Takes the whole selection off: its effect, or on the clip's opacity only its smart masks.
fn remove(app: &mut FilmcraftApp, sel: MaskSel, item: &TrackItem) {
    run(app, "masks.stopSmartSelect", json!({"clip": sel.clip.0}));
    let Some(effect) = item.effects.get(sel.effect) else { return };
    let drawn = effect.masks.iter().any(|m| m.matte.is_none());
    if effect.effect != "opacity" && !drawn {
        run(app, "effects.remove", json!({"clip": sel.clip.0, "index": sel.effect}));
        return;
    }
    let smart: Vec<usize> = effect.masks.iter().enumerate().filter(|(_, m)| m.matte.is_some()).map(|(i, _)| i).collect();
    let removed = app.session.edit_group("Remove Selection", |s| {
        for mask in smart.iter().rev() {
            s.execute("masks.remove", json!({"clip": sel.clip.0, "effect": sel.effect, "mask": mask}))?;
        }
        Ok(())
    });
    if let Err(error) = removed {
        app.ui.status = error.to_string();
    }
}

/// The selected clip when it is something that lies over the video: a title, a sticker, anything on a higher track.
fn sticker(app: &FilmcraftApp) -> Option<(ClipId, TrackItem)> {
    let (clip, item) = selected(app)?;
    let (track, _) = app.session.active_sequence()?.find_item(clip)?;
    let lowest = app.session.active_sequence()?.video_tracks.first().is_some_and(|t| t.id == track);
    let title = app.session.project.item(item.item).is_some_and(|i| matches!(i.kind, ItemKind::Graphic { .. }));
    (title || !lowest).then_some((clip, item))
}

fn following(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    Text::new(tl!("Let text or a sticker follow along")).show(ui);
    let Some((clip, item)) = sticker(app) else {
        Notice::new(Tone::Neutral, tl!("Select a title or sticker on the timeline, above your video.")).layout(NoticeLayout::Inline).show(ui);
        return;
    };
    let busy = app.session.follow_jobs.iter().any(|j| j.clip == clip);
    let moves = item.effect("motion").and_then(|m| m.param("position")).is_some_and(filmcraft_project::Param::is_animated);
    Row::new().fill_width().gap(Gap::Tight).wrap(true).show(ui, |ui, _| {
        if Button::new(tl!("Choose what to follow"))
            .icon(IconId::new("mouse_pointer_2"))
            .enabled(!busy)
            .tooltip(tl!("Then click on something in the picture, best a spot with a clear edge or pattern."))
            .automation_key("smart.follow")
            .show(ui)
            .clicked()
        {
            point(app, "motion.follow", json!({"clip": clip.0}));
        }
        if moves && Button::new(tl!("Stop following")).variant(Variant::GHOST).automation_key("smart.unfollow").show(ui).clicked() {
            run(app, "motion.stopFollowing", json!({"clip": clip.0}));
        }
    });
}
