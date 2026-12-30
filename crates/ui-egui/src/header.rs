//! The header bar: Home and the menus on the left, the document title centred, Help, the workspace name and quick
//! actions on the right. On macOS the native menu bar carries the menus as well.

use craft::theme_store::Scope;
use std::cell::RefCell;

use craft::behavior::IconId;
use craft::menu::MenuBarUi;
use craft::ui::buttons::{IconButton, ToggleButton};
use craft::ui::contract::{Bind, BodyCx, PopupKind, Props as _, Show as _, ShowContainer as _, clicked};
use craft::ui::patterns::dock::{SwitcherActions, SwitcherKind, WorkspaceSwitcher};
use craft::ui::runtime::commands::CommandRef;
use craft::ui::shell::{Title, TitleBar, TitleCentre};
use craft::ui::style::{GlyphRole, Variant};

use crate::FilmcraftApp;
use crate::state::Mode;

/// The workspace commands of the switcher's list, after the workspaces themselves. The ids are the
/// automation keys' tails as well (`header.workspaces.<action>`).
const WORKSPACE_ACTIONS: [&str; 4] = ["reset", "saveChanges", "saveAs", "edit"];

/// Draws the header in the title slot: Home and the menus at the start, the
/// document title in the gap, then Help, the workspace switcher with its commands (Reset to
/// Saved Layout, Save Changes to this Workspace, Save as New Workspace…, Edit Workspaces…) and the
/// quick actions at the end. A move band and the window's caption buttons are the title bar's.
///
/// With no project open (the launch screen) the bar keeps every control, Progress only while a job runs: Help,
/// switching workspaces (their Reset, Save and Edit commands act on a project's layout), Appearance Mode and Full
/// screen work, and Quick Export, Search and Volume, which act on a project, show disabled with a tooltip that says to
/// open or create one. The pages are in the page bar at the window's foot (`page_bar`).
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, _cx: &mut BodyCx<'_>) {
    let title = Title::new(app.document_title());
    let project_open = app.project_open();
    let home = app.ui.mode == Mode::Home;
    let show_menu_bar = app.ui.show_menu_bar;
    // The start and the end of the bar run one after the other inside one bar pass, never nested,
    // and both edit the app.
    let app = RefCell::new(app);
    // The project title shows under a native window frame too, as production's header always
    // showed it.
    // Production centred the title in the room between the menus and the end controls, not on the window.
    // Its popups (the workspace list, Quick Export) open under the bar, as production's hung from the bar's bottom edge.
    let bar = TitleBar::new().title_when_native().title_centre(TitleCentre::Gap).popups_below().show_titled(
        ui,
        title,
        |ui, _| {
            let mut guard = app.borrow_mut();
            let app: &mut FilmcraftApp = &mut guard;
            // Home at the header's icon size, as the quick actions at the end (production's 14-point house), on while
            // its page shows.
            let house = IconButton::new(IconId::new("home"))
                .label(tl!("Home").to_string())
                .tooltip(tl!("Home").to_string())
                .selected(home)
                .glyphs(GlyphRole::Header)
                .automation_key("header.home")
                .show(ui);
            if clicked(&house) {
                app.ui.mode = Mode::Home;
            }
            if show_menu_bar {
                MenuBarUi::new(&app.menu_bar).show(ui);
            }
        },
        |ui, _| {
            let mut guard = app.borrow_mut();
            let app: &mut FilmcraftApp = &mut guard;
            let ctx = ui.ctx().clone();
            // Help: always one click away, a quiet button that opens the Help panel.
            let help = ToggleButton::new(tl!("Help").to_string(), Bind::given(app.ui.help.open))
                .icon(IconId::new("chat"))
                .variant(Variant::GHOST)
                .tooltip(tl!("Opens the Help panel: ask how to do something.").to_string())
                .automation_key("header.help")
                .show(ui);
            if help.value().is_some() {
                crate::panels::help::toggle(app);
            }
            let rows: Vec<CommandRef> = WORKSPACE_ACTIONS.iter().map(|action| CommandRef::new(format!("window.workspace.{action}"))).collect();
            // The workspace lays out the editor's panels; picked on Home, it is the layout the editor opens in.
            let switched = WorkspaceSwitcher::new(&app.workspaces)
                // The name with the workspaces glyph after it, one face that opens the list.
                .kind(SwitcherKind::CapsMark)
                // The header's list shows Reset, Save Changes, Save as New and Edit under the names.
                .actions(SwitcherActions::Inline)
                .commands(rows)
                .automation_keys("header.workspaceName", "header.workspaces")
                .show(ui)
                .switched;
            if let Some(name) = switched {
                app.set_workspace(&name);
            }
            // Appearance Mode: click for the next one (Auto, Light, Dark); the icon shows the current one.
            // The mode the theme selection shows, which a theme picked from any surface sets, not the saved preference.
            let (icon, mode) = match app.theme.shown(&Scope::Suite).mode {
                Some(craft::theme::ModeChoice::System) => ("monitor", tl!("Sync with system")),
                Some(craft::theme::ModeChoice::Light) => ("sun", tl!("Light")),
                _ => ("moon", tl!("Dark")),
            };
            let tip = format!("{}: {mode}", tl!("Appearance Mode"));
            let appearance =
                IconButton::new(IconId::new(icon)).label(tip.clone()).tooltip(tip).glyphs(GlyphRole::Header).automation_key("header.appearance").show(ui);
            let _ =
                craft::ui::menu::Menu::context(tl!("Appearance Mode"), &appearance).show(ui, |ui, _| crate::panels::settings::appearance_context_menu(app, ui));
            if clicked(&appearance) {
                crate::panels::settings::cycle_appearance(app, &ctx);
            }
            quick_actions(app, ui, project_open);
            let full = IconButton::new(IconId::new("maximize_2"))
                .label(tl!("Full screen").to_string())
                .tooltip(tl!("Full screen").to_string())
                .glyphs(GlyphRole::Header)
                .automation_key("header.fullscreen")
                .show(ui);
            if clicked(&full) {
                let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
            }
        },
    );
    // The bar only reports its Close button. The close goes the way of File ▸ Exit, so unsaved changes ask first (#5683).
    if bar.close_requested {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// The tooltip of a control that acts on a project while none is open.
fn needs_project(name: &str) -> String {
    tlf!("{name}: open or create a project first", name = name)
}

/// The quick actions: Quick Export, Progress, Search and Volume. With no project open, Quick Export, Search and Volume
/// show disabled and say why, and Progress shows only while a job runs.
fn quick_actions(app: &mut FilmcraftApp, ui: &mut egui::Ui, project_open: bool) {
    let tip = |name: &str| if project_open { name.to_string() } else { needs_project(name) };
    // The button shows the on look while its popover is open.
    let quick_open = app.ui.export.quick_open && project_open;
    let quick = IconButton::new(IconId::new("export"))
        .label(tl!("Quick Export").to_string())
        .tooltip(tip(tl!("Quick Export")))
        .enabled(project_open)
        .popup(PopupKind::Dialog)
        .expanded(quick_open)
        .selected(quick_open)
        .glyphs(GlyphRole::Header)
        .automation_key("header.quickExport")
        .show(ui);
    if project_open {
        crate::panels::export_mode::quick_export(app, ui, &quick);
    }
    if project_open || app.background_job_running() {
        progress_button(app, ui);
    }
    let search = IconButton::new(IconId::new("search"))
        .label(tl!("Search").to_string())
        .tooltip(tip(tl!("Search")))
        .enabled(project_open)
        .glyphs(GlyphRole::Header)
        .automation_key("header.search")
        .show(ui);
    if project_open && clicked(&search) {
        // The Effects panel is the editor's: from Home or another page, the editor shows it.
        app.set_mode(Mode::Edit);
        app.show_panel(crate::dock::PanelKind::Effects);
    }
    let volume = IconButton::new(IconId::new("volume"))
        .label(tl!("Volume").to_string())
        .tooltip(tip(tl!("Volume")))
        .enabled(project_open)
        .glyphs(GlyphRole::Header)
        .automation_key("header.volume")
        .show(ui);
    if project_open && clicked(&volume) {
        app.ui.status = tl!("Master volume: use the Audio Track Mixer").into();
    }
}

/// Progress: the Export page, where the queue's jobs show.
fn progress_button(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let progress = IconButton::new(IconId::new("bell"))
        .label(tl!("Progress").to_string())
        .tooltip(tl!("Progress").to_string())
        .glyphs(GlyphRole::Header)
        .automation_key("header.notifications")
        .show(ui);
    if clicked(&progress) {
        app.set_mode(Mode::Export);
    }
}
