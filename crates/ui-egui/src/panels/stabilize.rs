//! Stabilizing in the interface: the Stabilize row of Effect Controls, and the click in the Program
//! picture that Clip ▸ Stabilize on a Point… waits for.
//!
//! Automation ids: `effectControls.warp_stabilizer.stabilize` (automatic, or Stop while it runs),
//! `effectControls.warp_stabilizer.point`, `effectControls.warp_stabilizer.again`, `stabilize.pointing`.

use craft::behavior::{CancelReason, Cursor, PaintedCursor};
use craft::theme::variant::Tone;
use craft::ui::buttons::{Button, ToggleButton};
use craft::ui::contract::{Bind, Gap, Politeness, Props as _, Show as _, ShowContainer as _};
use craft::ui::layout_components::Row;
use craft::ui::notices::{Notice, NoticeAction, NoticeLayout};
use craft::ui::primitives::Draw;
use craft_ui::canvas::{CanvasTool, ToolAction, ToolContext, ToolKey, ToolPath, ToolPointer};
use filmcraft_engine::stabilizer;
use filmcraft_project::{ClipId, EffectInstance};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// A click in the Program picture that is being waited for.
#[derive(Default)]
pub struct Pointing {
    tool: PointTool,
    /// The keyboard focus was asked for, so Escape and Enter work.
    focused: bool,
}

/// Reports where the picture is clicked. Enter takes the middle of the picture, Escape gives up.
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
        ToolPath::Command("clip.stabilizePoint")
    }
}

/// Asks for a click in the Program picture; the clip there is then stabilized on that point.
pub(crate) fn point(app: &mut FilmcraftApp) -> Result<Value, String> {
    crate::panels::menu_commands::enabled(app, "clip.stabilizePoint")?;
    let ph = app.session.playhead();
    let shown = app.session.active_sequence().is_some_and(|q| q.video_tracks.iter().flat_map(|t| &t.items).any(|it| it.start <= ph && ph < it.end()));
    if !shown {
        let why = tl!("Put the playhead on the video first.").to_string();
        app.ui.status = why.clone();
        return Err(why);
    }
    if app.playback.playing {
        app.stop();
    }
    crate::panels::eyedropper::disarm(app);
    crate::panels::smart_select::stop_pointing(app);
    app.show_panel(crate::dock::PanelKind::Program);
    app.steady_point = Some(Pointing::default());
    Ok(json!({"waiting": "point"}))
}

/// Whether the canvas should take the keyboard focus for the tool, once.
pub(crate) fn take_focus(app: &mut FilmcraftApp) -> bool {
    app.steady_point.as_mut().is_some_and(|p| !std::mem::replace(&mut p.focused, true))
}

pub(crate) fn tool(app: &mut FilmcraftApp) -> Option<&mut dyn CanvasTool> {
    app.steady_point.as_mut().map(|p| &mut p.tool as &mut dyn CanvasTool)
}

/// What to do now, above the picture.
pub(crate) fn hint(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let shown = Notice::new(Tone::Neutral, tl!("Click on what has to stay still. Best is a spot with a clear edge or pattern."))
        .layout(NoticeLayout::Bar)
        .announce(Politeness::Polite)
        .action(NoticeAction::new(tl!("Cancel")).part("cancel"))
        .automation_key("stabilize.pointing")
        .show(ui);
    if shown.action == Some(0) {
        app.steady_point = None;
    }
}

/// Stabilizes on the clicked point.
pub(crate) fn finish(app: &mut FilmcraftApp) {
    let Some(Pointing { tool, .. }) = &app.steady_point else { return };
    if tool.dismissed {
        app.steady_point = None;
        return;
    }
    let Some(settings) = app.session.active_sequence().map(|q| q.settings.clone()) else { return };
    let (w, h) = (f64::from(settings.width), f64::from(settings.height));
    // the canvas's document is in square pixels, the command takes the sequence's
    let aspect = crate::panels::monitor_view::pixel_aspect(app, crate::panels::monitor::Which::Program);
    let at = match (tool.centre, tool.at) {
        (true, _) => [w / 2.0, h / 2.0],
        (false, Some([x, y])) => [x / aspect, y],
        (false, None) => return,
    };
    if !(0.0..w).contains(&at[0]) || !(0.0..h).contains(&at[1]) {
        // beside the picture: keep waiting
        if let Some(p) = app.steady_point.as_mut() {
            p.tool.at = None;
        }
        return;
    }
    app.steady_point = None;
    run(app, "clip.stabilizePoint", json!({"at": at}));
}

fn run(app: &mut FilmcraftApp, command: &str, params: Value) {
    match app.session.execute(command, params) {
        Ok(_) => {}
        // the person pressed a button: the reason alone, without the command's name
        Err(filmcraft_engine::EngineError::BadParams { msg, .. }) => app.ui.status = crate::i18n::t(&msg).to_string(),
        Err(error) => app.ui.status = error.to_string(),
    }
}

/// Warp Stabilizer's Stabilize row: automatic or on a point, Stop while the analysis runs. A clip
/// that was cut or re-timed since asks to be stabilized again.
pub(crate) fn row(app: &mut FilmcraftApp, ui: &mut egui::Ui, clip: ClipId, idx: usize, e: &EffectInstance) {
    let key = |part: &str| format!("effectControls.{}.{part}", e.effect);
    let target = json!({"clip": clip.0, "effect": idx});
    if stabilizer::running(&app.session, clip, idx) {
        if Button::new(tl!("Stop")).automation_key(key("stabilize")).show(ui).clicked() {
            run(app, "effects.stopStabilize", target);
        }
        return;
    }
    Row::new().gap(Gap::Tight).show(ui, |ui, _| {
        if stabilizer::needs_analysis(&app.session, clip, idx) {
            if Button::new(tl!("Stabilize Again")).tooltip(tl!("The clip has changed since it was stabilized.")).automation_key(key("again")).show(ui).clicked()
            {
                run(app, "effects.stabilize", target.clone());
            }
            return;
        }
        let on = e.analysis.is_some();
        let on_point = stabilizer::chosen_point(e).is_some();
        let automatic = ToggleButton::new(tl!("Auto"), Bind::given(on && !on_point))
            .tooltip(tl!("Automatic: calms the whole picture."))
            .automation_key(key("stabilize"))
            .show(ui);
        if automatic.value().is_some() {
            run(app, "clip.stabilize", json!({"clips": [clip.0]}));
        }
        let lost = stabilizer::point_lost(&app.session, clip, idx);
        let about = lost.map_or_else(
            || tl!("Then click in the picture on what has to stay still.").to_string(),
            |seconds| tlf!("Point out of sight for {seconds} s", seconds = format!("{seconds:.1}")),
        );
        let chosen = ToggleButton::new(tl!("Point…"), Bind::given(on && on_point)).tooltip(about).automation_key(key("point")).show(ui);
        if chosen.value().is_some()
            && let Err(why) = point(app)
        {
            app.ui.status = why;
        }
    });
}
