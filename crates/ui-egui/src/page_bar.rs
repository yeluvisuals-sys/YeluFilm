//! The page bar at the window's foot: the stages of making a film in their usual order, from bringing media in to
//! exporting it. Import and Export are modes of the window; the pages between them are the editor's workspaces.
//! It shows while a project is open.
//!
//! Automation ids: `page.<id>` with the ids of [`PAGES`].

use craft::behavior::IconId;
use craft::theme::Variant;
use craft::ui::buttons::ToggleButton;
use craft::ui::contract::{Bind, Gap, Props as _, RowAlign, Show as _, ShowContainer as _};
use craft::ui::layout_components::Row;

use crate::FilmcraftApp;
use crate::state::Mode;

/// The bar's height in points.
pub(crate) const HEIGHT: f32 = 40.0;
/// The space above the buttons, which puts them in the bar's middle.
const TOP: f32 = 8.0;

/// Where a page leads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Mode(Mode),
    Workspace(&'static str),
}

/// The pages: automation id, icon and place.
const PAGES: [(&str, &str, Place); 7] = [
    ("import", "import", Place::Mode(Mode::Import)),
    ("assembly", "sequence", Place::Workspace("Assembly")),
    ("editing", "rolling_edit", Place::Workspace("Editing")),
    ("effects", "sparkle_filled", Place::Workspace("Effects")),
    ("color", "adjustments", Place::Workspace("Color")),
    ("audio", "volume", Place::Workspace("Audio")),
    ("export", "export", Place::Mode(Mode::Export)),
];

/// Whether the page bar shows.
pub(crate) fn shown(app: &FilmcraftApp) -> bool {
    app.project_open()
}

/// Shows the bar in the room of `ui`, its pages in the middle.
pub(crate) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let current = app.workspaces.current.clone();
    let mut picked = None;
    ui.add_space(TOP);
    Row::new().fill_width().align(RowAlign::Center).show(ui, |ui, _| {
        Row::new().gap(Gap::Tight).show(ui, |ui, _| {
            for (id, icon, place) in PAGES {
                let (label, on) = match place {
                    Place::Mode(mode) => (if mode == Mode::Import { tl!("Import") } else { tl!("Export") }, app.ui.mode == mode),
                    Place::Workspace(name) => {
                        (crate::i18n::t(name), app.ui.mode == Mode::Edit && crate::dock::workspace_id(&app.workspaces, name).as_ref() == Some(&current))
                    }
                };
                let page = ToggleButton::new(label.to_string(), Bind::given(on))
                    .icon(IconId::new(icon))
                    .variant(Variant::GHOST)
                    .automation_key(format!("page.{id}"))
                    .show(ui);
                if page.value().is_some() {
                    picked = Some(place);
                }
            }
        });
    });
    match picked {
        Some(Place::Mode(mode)) => app.set_mode(mode),
        Some(Place::Workspace(name)) => {
            app.set_workspace(name);
            app.set_mode(Mode::Edit);
        }
        None => {}
    }
}
