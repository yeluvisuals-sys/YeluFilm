//! Music and Sounds panel: listen to the built-in music and sound effects and put them on the timeline. Its third page
//! finds music that others made free to use, through Openverse (desktop only: `filmcraft-online`).
//!
//! The library's sounds are made on this computer by the `sounds.*` commands, in a background job. A search or a
//! download starts only by its button. Online music keeps the line that names its maker with the clip, and the Export
//! page puts it in the description of a YouTube video.
//!
//! Automation ids: `sounds.page.<page>`, `sounds.query`, `sounds.length`, `sounds.play.<id>`, `sounds.add.<id>`,
//! `sounds.online.*`.

use craft::behavior::IconId;
use craft::theme::{ControlSize, Variant};
use craft::ui::buttons::{Button, IconButton};
use craft::ui::choice::Segmented;
use craft::ui::contract::{Bind, Entry, FieldLayout, Gap, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Shade, Text};
use craft::ui::form::Field;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::pickers::Select;
use craft::ui::sections::Panel;
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;
use filmcraft_engine::sound_library;
use filmcraft_sounds as library;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::i18n::t;

/// The lengths of music to choose from, in seconds; 0 follows the video.
const LENGTHS: [u32; 7] = [0, 15, 30, 60, 90, 120, 180];
/// Longer music is made in full only when it is added.
const LISTEN_SECONDS: u32 = 60;

/// The pages of the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Page {
    #[default]
    Music,
    Effects,
    Online,
}

/// What the panel shows (UI state, so agents can read and set it).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SoundsUi {
    pub page: Page,
    pub query: String,
    /// The length of new music in seconds; 0 follows the video.
    pub length: u32,
}

/// What is going on: the sound that plays and the one being made.
#[derive(Default)]
pub(crate) struct State {
    /// The sound that plays, and when it ends.
    playing: Option<(String, f64)>,
    making: Option<Making>,
    #[cfg(not(target_arch = "wasm32"))]
    online: online::Online,
}

struct Making {
    job: u64,
    id: &'static str,
    params: Value,
    add: bool,
}

enum Action {
    Listen(&'static library::Sound),
    Add(&'static library::Sound),
    Stop,
}

/// The sound that plays now.
fn playing(app: &FilmcraftApp) -> Option<&str> {
    app.sounds.playing.as_ref().filter(|_| app.playback.tts_preview).map(|(id, _)| id.as_str())
}

/// The seconds of music that reach from the playhead to the end of the video, or a minute without enough video.
fn video_seconds(app: &FilmcraftApp) -> u32 {
    let end = app.session.active_sequence().and_then(|seq| seq.video_tracks.iter().map(filmcraft_project::Track::end).max()).unwrap_or_default();
    // the last note rings for up to a second more
    let left = (end - app.session.playhead()).seconds() - 1.0;
    if left >= f64::from(library::MIN_SECONDS) { left.min(f64::from(library::MAX_SECONDS)) as u32 } else { library::DEFAULT_SECONDS as u32 }
}

/// Finishes what a job made, and ends a sound that played out. Runs every frame, also when the panel is hidden.
pub(crate) fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if let Some(making) = &app.sounds.making {
        match super::tts::job_outcome(app, making.job) {
            None => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            Some(outcome) => {
                if let Some(making) = app.sounds.making.take() {
                    match outcome {
                        Ok(()) => finish(app, making.id, making.params, making.add),
                        Err(error) => app.ui.status = tlf!("The sound could not be made: {error}", error = error),
                    }
                }
            }
        }
    }
    if let Some((_, until)) = &app.sounds.playing {
        let left = until - app.now();
        if !app.playback.tts_preview {
            app.sounds.playing = None;
        } else if left <= 0.0 {
            app.sounds.playing = None;
            app.stop();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    online::poll(app);
}

/// Makes the sound in the background, then plays it or puts it on the timeline.
fn start(app: &mut FilmcraftApp, sound: &'static library::Sound, add: bool) {
    let chosen = if app.ui.sounds.length == 0 { video_seconds(app) } else { app.ui.sounds.length };
    let seconds = if add { chosen } else { chosen.min(LISTEN_SECONDS) };
    let params = json!({"id": sound.id, "length": seconds, "name": t(sound.name), "fit": true});
    match app.session.execute("sounds.render", json!({"id": sound.id, "length": seconds})) {
        Ok(made) => match made["job"].as_u64() {
            Some(job) => app.sounds.making = Some(Making { job, id: sound.id, params, add }),
            None => finish(app, sound.id, params, add),
        },
        Err(error) => app.ui.status = error.to_string(),
    }
}

fn finish(app: &mut FilmcraftApp, id: &str, params: Value, add: bool) {
    if add {
        put(app, "sounds.add", params);
        return;
    }
    match app.session.execute("sounds.preview", params) {
        Ok(_) => listen(app, id),
        Err(error) => app.ui.status = error.to_string(),
    }
}

/// Runs a command that puts a sound on the timeline and says where it went.
fn put(app: &mut FilmcraftApp, command: &str, params: Value) {
    app.ui.status = match app.session.execute(command, params) {
        Ok(added) => tlf!("Added on {track}", track = added["track"].as_str().unwrap_or_default()),
        Err(error) => error.to_string(),
    };
}

/// Plays `Session::sound_preview`.
fn listen(app: &mut FilmcraftApp, id: &str) {
    match app.play_sound_preview() {
        Ok(seconds) => app.sounds.playing = Some((id.to_string(), app.now() + seconds)),
        Err(error) => app.ui.status = error,
    }
}

fn note(ui: &mut egui::Ui, text: impl Into<craft::ui::runtime::env::Label>) {
    Text::new(text).role(TypeRole::Caption).shade(Shade::Muted).sizing(Sizing::FillWidth).show(ui);
}

/// One sound: play or stop, its name, and Add. Gives which button was pressed.
fn sound_row(ui: &mut egui::Ui, id: &str, name: &str, about: Option<&str>, plays: bool, can: (bool, bool)) -> (bool, bool) {
    let mut pressed = (false, false);
    Row::new().fill_width().show(ui, |ui, _| {
        let (icon, label) = if plays { ("square", tlf!("Stop {name}", name = name)) } else { ("play_filled", tlf!("Listen to {name}", name = name)) };
        pressed.0 = IconButton::new(IconId::new(icon)).label(label).enabled(can.0 || plays).automation_key(format!("sounds.play.{id}")).show(ui).clicks > 0;
        Stack::new().sizing(Sizing::FillWidth).gap(Gap::None).show(ui, |ui, _| {
            Text::new(name.to_string()).sizing(Sizing::FillWidth).show(ui);
            if let Some(about) = about {
                note(ui, about.to_string());
            }
        });
        pressed.1 = Button::new(tl!("Add"))
            .size(ControlSize::Sm)
            .enabled(can.1)
            .tooltip(tlf!("Add {name} at the playhead", name = name))
            .automation_key(format!("sounds.add.{id}"))
            .show(ui)
            .clicked();
    });
    pressed
}

/// Shows the panel.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let pages = [
        Entry::new(Page::Music, tl!("Music")).full_key("sounds.page.music"),
        Entry::new(Page::Effects, tl!("Sound effects")).full_key("sounds.page.effects"),
        #[cfg(not(target_arch = "wasm32"))]
        Entry::new(Page::Online, tl!("More music")).full_key("sounds.page.online"),
    ];
    let mut action = None;
    Panel::new(tl!("Music and Sounds")).show(ui, |ui, _| {
        Stack::new().fill_width().gap(Gap::Section).show(ui, |ui, _| {
            Segmented::new(tl!("Music and Sounds"), Bind::bound(&mut app.ui.sounds.page), &pages).sizing(Sizing::FillWidth).show(ui);
            match app.ui.sounds.page {
                #[cfg(not(target_arch = "wasm32"))]
                Page::Online => online::show(app, ui),
                page => action = built_in(app, ui, page),
            }
        });
    });
    match action {
        Some(Action::Listen(sound)) => start(app, sound, false),
        Some(Action::Add(sound)) => start(app, sound, true),
        Some(Action::Stop) => app.stop(),
        None => {}
    }
}

/// The library's music or effects, by group.
fn built_in(app: &mut FilmcraftApp, ui: &mut egui::Ui, page: Page) -> Option<Action> {
    let music = page != Page::Effects;
    let kind = if music { library::Kind::Music } else { library::Kind::Effect };
    TextField::search(tl!("Search sounds"), Bind::bound(&mut app.ui.sounds.query))
        .placeholder(if music { tl!("Calm, happy, piano…") } else { tl!("Whoosh, click, rain…") })
        .sizing(Sizing::FillWidth)
        .automation_key("sounds.query")
        .show(ui);
    if music {
        let lengths: Vec<_> = LENGTHS
            .iter()
            .map(|&seconds| {
                let label = match seconds {
                    0 => tl!("As long as my video").to_string(),
                    1..60 => tlf!("{n} seconds", n = seconds),
                    _ => tlf!("{time} min", time = format!("{}:{:02}", seconds / 60, seconds % 60)),
                };
                Entry::new(seconds, label)
            })
            .collect();
        Field::new(tl!("Length")).layout(FieldLayout::Above).show(ui, |ui, _| {
            Select::new(tl!("Length"), Bind::bound(&mut app.ui.sounds.length), &lengths).sizing(Sizing::FillWidth).automation_key("sounds.length").show(ui);
        });
    }
    let found: Vec<_> = sound_library::search(&app.ui.sounds.query, t).into_iter().filter(|sound| sound.kind() == kind).collect();
    let now_playing = playing(app).map(str::to_string);
    let making = app.sounds.making.as_ref().map(|making| making.id);
    let has_sequence = app.session.active_sequence().is_some();
    let mut action = None;
    if found.is_empty() {
        note(ui, tl!("Nothing fits these words. Try another word."));
    }
    for group in library::GROUPS {
        let sounds: Vec<_> = found.iter().copied().filter(|sound| sound.group == group).collect();
        if sounds.is_empty() {
            continue;
        }
        Stack::new().fill_width().gap(Gap::Tight).show(ui, |ui, _| {
            Text::new(t(group)).role(TypeRole::BodyStrong).show(ui);
            for &sound in &sounds {
                let plays = now_playing.as_deref() == Some(sound.id);
                let about = (making == Some(sound.id)).then(|| tl!("One moment, the sound is being made…"));
                let idle = making.is_none();
                match sound_row(ui, sound.id, t(sound.name), about, plays, (idle, idle && has_sequence)) {
                    (true, _) if plays => action = Some(Action::Stop),
                    (true, _) => action = Some(Action::Listen(sound)),
                    (_, true) => action = Some(Action::Add(sound)),
                    _ => {}
                }
            }
        });
    }
    note(ui, tl!("Made for YeluFilm. You may use it in every video, also for work, and you don't have to name anyone."));
    action
}

/// Free music by others.
#[cfg(not(target_arch = "wasm32"))]
mod online {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, TryRecvError};

    use craft::theme::variant::Tone;
    use craft::ui::display::Progress as ProgressBar;
    use craft::ui::notices::{Notice, NoticeAction, NoticeLayout};
    use filmcraft_online::openverse::{self, Kind, Track};
    use filmcraft_online::{Failure, Progress};

    use super::*;

    const OPENVERSE: &str = "https://openverse.org";
    /// Only the start of a long piece is unpacked to listen to.
    const MAX_LISTEN: f64 = 180.0;

    #[derive(Default)]
    pub(super) struct Online {
        query: String,
        searching: Option<Receiver<Result<Vec<Track>, Failure>>>,
        found: Option<Result<Vec<Track>, Failure>>,
        fetching: Option<Fetching>,
        failure: Option<Failure>,
    }

    struct Fetching {
        track: Track,
        add: bool,
        progress: Arc<Progress>,
        file: Receiver<Result<(PathBuf, Option<library::Audio>), Failure>>,
    }

    fn arrived<T>(receiver: &Receiver<Result<T, Failure>>) -> Option<Result<T, Failure>> {
        match receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Failure::Offline)),
        }
    }

    pub(super) fn poll(app: &mut FilmcraftApp) {
        let online = &mut app.sounds.online;
        if let Some(found) = online.searching.as_ref().and_then(arrived) {
            online.searching = None;
            online.found = Some(found);
        }
        let Some(result) = online.fetching.as_ref().and_then(|fetching| arrived(&fetching.file)) else { return };
        let Some(fetching) = online.fetching.take() else { return };
        match result {
            Ok((_, Some(audio))) => {
                app.session.sound_preview = Some(Arc::new(audio));
                listen(app, &fetching.track.id);
            }
            Ok((path, None)) => {
                let track = &fetching.track;
                let params = json!({"path": path.to_string_lossy(), "copy": true, "fit": true, "credit": track.credit, "source": track.page});
                put(app, "sounds.addFile", params);
            }
            Err(Failure::Cancelled) => {}
            Err(failure) => app.sounds.online.failure = Some(failure),
        }
    }

    /// Where downloads are kept: the data folder, or a temporary one for a session that keeps nothing.
    fn folder(app: &FilmcraftApp) -> Result<PathBuf, Failure> {
        match app.session.prefs_path.as_ref().and_then(|path| path.parent()) {
            Some(dir) => Ok(dir.join("Sounds")),
            None => filmcraft_engine::private_temp_dir().map(|dir| dir.join("Sounds")).map_err(|error| Failure::File(error.to_string())),
        }
    }

    fn fetch(app: &mut FilmcraftApp, ctx: &egui::Context, track: Track, add: bool) {
        app.sounds.online.failure = None;
        let dir = match folder(app) {
            Ok(dir) => dir,
            Err(failure) => {
                app.sounds.online.failure = Some(failure);
                return;
            }
        };
        let progress = Arc::new(Progress::default());
        let (media, ctx) = (app.session.media.clone(), ctx.clone());
        let (wanted, shared) = (track.clone(), progress.clone());
        let file = filmcraft_online::run(
            move || {
                let path = openverse::download(&wanted, &dir, &shared)?;
                if add {
                    return Ok((path, None));
                }
                let audio = unpack(&media, &path)?;
                Ok((path, Some(audio)))
            },
            move || ctx.request_repaint(),
        );
        app.sounds.online.fetching = Some(Fetching { track, add, progress, file });
    }

    /// The sound of a downloaded file.
    fn unpack(media: &filmcraft_engine::MediaPool, path: &std::path::Path) -> Result<library::Audio, Failure> {
        let unreadable = |error: String| Failure::File(error);
        let bytes = std::fs::read(path).map_err(|error| unreadable(error.to_string()))?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let source = media.open_bytes(&name, bytes.into()).map_err(|error| unreadable(error.to_string()))?;
        let seconds = source.info().duration.seconds().min(MAX_LISTEN);
        let sound = source.audio(0, (seconds * f64::from(library::RATE)) as usize, library::RATE).map_err(|error| unreadable(error.to_string()))?;
        let mut channels = sound.channels.into_iter();
        let left = channels.next().ok_or_else(|| unreadable(tl!("The file has no sound.").to_string()))?;
        let right = channels.next().unwrap_or_else(|| left.clone());
        Ok(library::Audio { left, right })
    }

    fn failure_text(failure: &Failure) -> String {
        match failure {
            Failure::Offline | Failure::Cancelled => tl!("No connection to the music library. Check your internet and try again.").to_string(),
            Failure::Busy => tl!("The music library is busy. Try again in a few minutes.").to_string(),
            Failure::File(error) => tlf!("This file could not be used: {error}", error = error),
            other => tlf!("The music library gave an error: {error}", error = format!("{other:?}")),
        }
    }

    fn license(track: &Track) -> &'static str {
        if track.credit.is_some() { tl!("Free, name the maker") } else { tl!("Free, no name needed") }
    }

    enum Do {
        Search,
        Fetch(Track, bool),
        Visit(String),
        Stop,
        Cancel,
    }

    pub(super) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut todo = None;
        note(ui, tl!("Music by others that you may use in your videos, also for work. YeluFilm looks for it with Openverse."));
        let busy = app.sounds.online.searching.is_some();
        Row::new().fill_width().show(ui, |ui, _| {
            let typed = TextField::search(tl!("Search for free music"), Bind::bound(&mut app.sounds.online.query))
                .placeholder(tl!("For example: happy guitar"))
                .sizing(Sizing::FillWidth)
                .automation_key("sounds.online.query")
                .show(ui);
            let entered = typed.response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let can = !busy && !app.sounds.online.query.trim().is_empty();
            let button =
                Button::new(if busy { tl!("Searching…") } else { tl!("Search") }).variant(Variant::PRIMARY).enabled(can).automation_key("sounds.online.search");
            if button.show(ui).clicked() || (entered && can) {
                todo = Some(Do::Search);
            }
        });
        let now_playing = playing(app).map(str::to_string);
        let has_sequence = app.session.active_sequence().is_some();
        let online = &app.sounds.online;
        if let Some(fetching) = &online.fetching {
            let what =
                if fetching.add { tlf!("Adding {name}…", name = fetching.track.title) } else { tlf!("Fetching {name}…", name = fetching.track.title) };
            let shown = Notice::new(Tone::Neutral, what)
                .layout(NoticeLayout::Inline)
                .content(ProgressBar::new(fetching.progress.fraction()), |_| {})
                .action(NoticeAction::new(tl!("Cancel")).part("cancel"))
                .automation_key("sounds.online.fetch")
                .show(ui);
            if shown.action == Some(0) {
                todo = Some(Do::Cancel);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if let Some(failure) = online.failure.as_ref().or(online.found.as_ref().and_then(|found| found.as_ref().err())) {
            Notice::new(Tone::Warn, failure_text(failure)).layout(NoticeLayout::Inline).automation_key("sounds.online.failure").show(ui);
        }
        if let Some(Ok(found)) = &online.found {
            if found.is_empty() {
                note(ui, tl!("Nothing found. English words find the most, such as “happy guitar”."));
            }
            let idle = online.fetching.is_none();
            for track in found {
                let plays = now_playing.as_deref() == Some(track.id.as_str());
                let time = format!("{}:{:02}", track.seconds as u64 / 60, track.seconds as u64 % 60);
                let about =
                    [track.creator.as_str(), time.as_str(), license(track)].iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                match sound_row(ui, &track.id, &track.title, Some(&about), plays, (idle, idle && has_sequence)) {
                    (true, _) if plays => todo = Some(Do::Stop),
                    (true, _) => todo = Some(Do::Fetch(track.clone(), false)),
                    (_, true) => todo = Some(Do::Fetch(track.clone(), true)),
                    _ => {}
                }
                if !track.page.is_empty()
                    && Button::new(tl!("See the maker's page"))
                        .variant(Variant::GHOST)
                        .size(ControlSize::Sm)
                        .tooltip(track.page.clone())
                        .automation_key(format!("sounds.online.page.{}", track.id))
                        .show(ui)
                        .clicked()
                {
                    todo = Some(Do::Visit(track.page.clone()));
                }
            }
            if !found.is_empty() {
                note(
                    ui,
                    tl!(
                        "Openverse passes on what the makers say about their music. For important work, check the licence on the maker's page. YeluFilm puts the names you have to mention in the description of your YouTube video."
                    ),
                );
            }
        }
        if Button::new(tl!("Found with Openverse"))
            .variant(Variant::GHOST)
            .size(ControlSize::Sm)
            .tooltip(OPENVERSE)
            .automation_key("sounds.online.about")
            .show(ui)
            .clicked()
        {
            todo = Some(Do::Visit(OPENVERSE.into()));
        }
        match todo {
            Some(Do::Search) => {
                let online = &mut app.sounds.online;
                let query = online.query.trim().to_string();
                (online.found, online.failure) = (None, None);
                online.searching = Some(filmcraft_online::run(move || openverse::search(&query, Kind::Music), move || ctx.request_repaint()));
            }
            Some(Do::Fetch(track, add)) => fetch(app, &ctx, track, add),
            Some(Do::Visit(url)) => crate::links::open(app, &ctx, &url),
            Some(Do::Stop) => app.stop(),
            Some(Do::Cancel) => {
                if let Some(fetching) = &app.sounds.online.fetching {
                    fetching.progress.stop();
                }
            }
            None => {}
        }
    }
}
