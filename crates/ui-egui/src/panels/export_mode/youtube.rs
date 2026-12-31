//! The YouTube destination of the Export page. It works in two ways. Without set-up, Export opens YouTube's own upload
//! page when the file is ready. With a registration at Google (a file the person downloads there once) and a sign-in,
//! YeluFilm uploads the file itself (`filmcraft-online`). An upload starts only by the Export button, and a video is
//! private unless the person chooses otherwise.
//!
//! What goes with the video is UI state ([`YoutubeUi`], `ui.set {"export": {"youtube": …}}`); the registration and the
//! sign-in are secrets and stay out of it.
//!
//! Automation ids: `export.youtube.*`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use craft::behavior::IconId;
use craft::theme::variant::Tone;
use craft::theme::{ControlSize, Variant};
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, FieldLayout, Gap, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Progress as ProgressBar, Shade, Text};
use craft::ui::form::Field;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::notices::{Notice, NoticeAction, NoticeLayout};
use craft::ui::pickers::Select;
use craft::ui::sections::Section;
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;
use filmcraft_online::youtube::{self, Account, Audience, Details, Registration, SignedIn, Uploaded};
use filmcraft_online::{Failure, Progress};
use serde::{Deserialize, Serialize};

use crate::FilmcraftApp;

/// What goes with the video on YouTube.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct YoutubeUi {
    /// Export goes to YouTube.
    pub chosen: bool,
    pub title: String,
    pub description: String,
    /// Words to find the video by, with commas between them.
    pub tags: String,
    pub audience: Audience,
    pub made_for_kids: bool,
    /// The sequence the title and the description were filled in for.
    pub for_sequence: Option<u64>,
}

type Answer<T> = Receiver<Result<T, Failure>>;

/// The account and what is going on with it.
pub(crate) struct Youtube {
    account: Account,
    set_up_open: bool,
    signing_in: Option<(Answer<SignedIn>, Receiver<String>, Arc<Progress>)>,
    /// The export that goes to YouTube when it is ready, by its job and file.
    exporting: Option<(u64, PathBuf)>,
    uploading: Option<(Answer<Uploaded>, Arc<Progress>)>,
    outcome: Option<Outcome>,
}

enum Outcome {
    Uploaded(Uploaded),
    /// The file is ready and YouTube's page is open.
    Ready(PathBuf),
    Failed(Failure, Option<PathBuf>),
}

fn arrived<T>(receiver: &Answer<T>) -> Option<Result<T, Failure>> {
    match receiver.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(Failure::Offline)),
    }
}

impl Youtube {
    /// Reads the account kept in `dir`; `None` for a session that keeps nothing.
    pub(crate) fn new(dir: Option<&std::path::Path>) -> Self {
        Self { account: Account::load(dir), set_up_open: false, signing_in: None, exporting: None, uploading: None, outcome: None }
    }

    /// Whether a video is on its way to YouTube.
    pub(super) fn uploading(&self) -> bool {
        self.uploading.is_some()
    }

    /// Whether YeluFilm uploads the file itself.
    pub(super) fn direct(&self) -> bool {
        self.account.signed_in()
    }
}

/// Fills in the title and the credits of the music for the sequence that is exported, once for each sequence.
pub(super) fn fill_in(app: &mut FilmcraftApp) {
    let Some(id) = app.session.state.active_sequence else { return };
    if app.ui.export.youtube.for_sequence == Some(id.0) {
        return;
    }
    let name = app.session.project.item(id).map(|item| item.name.clone()).unwrap_or_default();
    let credits = credits(app);
    let draft = &mut app.ui.export.youtube;
    draft.for_sequence = Some(id.0);
    draft.title = name.chars().take(youtube::MAX_TITLE).collect();
    draft.description = credits.unwrap_or_default();
}

/// The makers to name, as a paragraph for the description.
fn credits(app: &FilmcraftApp) -> Option<String> {
    let credits = filmcraft_engine::sound_library::credits(&app.session);
    (!credits.is_empty()).then(|| format!("{}\n{}", tl!("Music:"), credits.join("\n")))
}

/// Remembers that the export `job` writes the file that goes to YouTube.
pub(super) fn follow(app: &mut FilmcraftApp, job: u64, path: &str) {
    app.youtube.outcome = None;
    app.youtube.exporting = Some((job, path.into()));
}

/// Runs every frame, also when another page shows.
pub(crate) fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if let Some((answer, address, _)) = &app.youtube.signing_in {
        let (address, answer) = (address.try_recv().ok(), arrived(answer));
        if let Some(url) = address {
            crate::links::open(app, ctx, &url);
        }
        if let Some(answer) = answer {
            app.youtube.signing_in = None;
            match answer.and_then(|session| app.youtube.account.sign_in(session)) {
                Ok(()) => app.youtube.outcome = None,
                Err(Failure::Cancelled) => {}
                Err(failure) => app.youtube.outcome = Some(Outcome::Failed(failure, None)),
            }
        }
    }
    if let Some((job, path)) = app.youtube.exporting.clone() {
        match crate::panels::tts::job_outcome(app, job) {
            None => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Some(Ok(())) => {
                app.youtube.exporting = None;
                if app.youtube.direct() {
                    upload(app, ctx, path);
                } else {
                    crate::links::open(app, ctx, youtube::UPLOAD_PAGE);
                    app.youtube.outcome = Some(Outcome::Ready(path));
                }
            }
            // the Export page and the Progress panel say why
            Some(Err(_)) => app.youtube.exporting = None,
        }
    }
    if let Some((answer, _)) = &app.youtube.uploading {
        if let Some(answer) = arrived(answer) {
            app.youtube.uploading = None;
            let path = app.youtube.outcome.take().and_then(|outcome| if let Outcome::Ready(path) = outcome { Some(path) } else { None });
            app.youtube.outcome = Some(match answer {
                Ok(video) => {
                    app.ui.status = tl!("Your video is on YouTube").into();
                    Outcome::Uploaded(video)
                }
                Err(failure) => {
                    if failure == Failure::SignedOut {
                        // what Google no longer knows is of no use here either
                        let _ = app.youtube.account.sign_out();
                    }
                    Outcome::Failed(failure, path)
                }
            });
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

fn upload(app: &mut FilmcraftApp, ctx: &egui::Context, path: PathBuf) {
    let draft = &app.ui.export.youtube;
    let details = Details {
        title: draft.title.trim().to_string(),
        description: draft.description.trim().to_string(),
        tags: draft.tags.split(',').map(str::trim).filter(|tag| !tag.is_empty()).map(str::to_string).collect(),
        audience: draft.audience,
        made_for_kids: draft.made_for_kids,
    };
    let progress = Arc::new(Progress::default());
    let (account, shared, ctx, file) = (app.youtube.account.clone(), progress.clone(), ctx.clone(), path.clone());
    let answer = filmcraft_online::run(move || youtube::upload(&account, &file, &details, &shared), move || ctx.request_repaint());
    app.youtube.uploading = Some((answer, progress));
    // kept for another try
    app.youtube.outcome = Some(Outcome::Ready(path));
}

fn failure_text(failure: &Failure) -> String {
    match failure {
        Failure::Offline => tl!("No connection to YouTube. Check your internet and try again.").to_string(),
        Failure::Cancelled => tl!("The upload was stopped.").to_string(),
        Failure::Busy => tl!("YouTube takes no more uploads for now. Try again tomorrow.").to_string(),
        Failure::File(error) => tlf!("This file could not be used: {error}", error = error),
        Failure::SignedOut => tl!("YouTube wants you to sign in again. Your video file is ready.").to_string(),
        Failure::Refused => tl!("Google did not get your permission. Sign in again and choose Continue.").to_string(),
        Failure::WrongRegistration => {
            tl!("This is not the right file. Make a client of the type Desktop app at Google and choose the file you download there.").to_string()
        }
        Failure::ServiceOff => tl!("Turn on YouTube Data API v3 for your project at Google, wait a few minutes and try again.").to_string(),
        Failure::NoChannel => tl!("This Google account has no YouTube channel yet. Make one on YouTube and try again.").to_string(),
        Failure::Other(error) => tlf!("YouTube gave an error: {error}", error = error),
    }
}

enum Do {
    Explain,
    Visit(String),
    Choose,
    SignIn,
    StopSignIn,
    SignOut,
    Forget,
    StopUpload,
    Again(PathBuf),
    Credits(String),
}

fn note(ui: &mut egui::Ui, text: &'static str) {
    Text::new(text).role(TypeRole::Caption).shade(Shade::Muted).sizing(Sizing::FillWidth).show(ui);
}

fn wide(label: &'static str, key: &str) -> Button<'static> {
    Button::new(label).sizing(Sizing::FillWidth).automation_key(format!("export.youtube.{key}"))
}

/// The form above the settings of the file.
pub(super) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let mut todo = None;
    fill_in(app);
    Stack::new().fill_width().gap(Gap::Section).show(ui, |ui, _| {
        outcome(app, ui, &mut todo);
        if app.youtube.direct() {
            form(app, ui, &mut todo);
        } else {
            note(ui, tl!("Export makes your video and then opens YouTube's upload page. There you choose the file and type the title."));
        }
        connection(app, ui, &mut todo);
    });
    match todo {
        Some(todo) => act(app, &ctx, todo),
        None => {}
    }
}

/// How the last or the running upload goes.
fn outcome(app: &FilmcraftApp, ui: &mut egui::Ui, todo: &mut Option<Do>) {
    if let Some((_, progress)) = &app.youtube.uploading {
        let shown = Notice::new(Tone::Neutral, tlf!("Uploading to YouTube: {percent} %", percent = (progress.fraction() * 100.0) as u32))
            .layout(NoticeLayout::Inline)
            .content(ProgressBar::new(progress.fraction()), |_| {})
            .action(NoticeAction::new(tl!("Stop")).part("stop"))
            .automation_key("export.youtube.upload")
            .show(ui);
        if shown.action == Some(0) {
            *todo = Some(Do::StopUpload);
        }
        return;
    }
    match &app.youtube.outcome {
        Some(Outcome::Uploaded(video)) => {
            // YouTube decides what an audience really became
            let text = match video.audience {
                Some(Audience::Public) => tl!("Your video is on YouTube. Everyone can see it."),
                Some(Audience::Unlisted) => tl!("Your video is on YouTube. Everyone with the link can see it."),
                _ => tl!("Your video is on YouTube. Only you can see it."),
            };
            let shown = Notice::new(Tone::Good, text)
                .layout(NoticeLayout::Inline)
                .action(NoticeAction::new(tl!("Open on YouTube")).part("open"))
                .automation_key("export.youtube.done")
                .show(ui);
            if shown.action == Some(0) {
                *todo = Some(Do::Visit(video.url()));
            }
        }
        Some(Outcome::Ready(path)) => {
            let shown = Notice::new(Tone::Good, tlf!("Your video is ready. Choose this file on YouTube's page: {path}", path = path.display()))
                .layout(NoticeLayout::Inline)
                .action(NoticeAction::new(tl!("Open YouTube again")).part("open"))
                .automation_key("export.youtube.ready")
                .show(ui);
            if shown.action == Some(0) {
                *todo = Some(Do::Visit(youtube::UPLOAD_PAGE.into()));
            }
        }
        Some(Outcome::Failed(failure, path)) => {
            let mut notice = Notice::new(Tone::Warn, failure_text(failure)).layout(NoticeLayout::Inline).automation_key("export.youtube.failure");
            let again = path.as_ref().filter(|_| app.youtube.direct());
            if again.is_some() {
                notice = notice.action(NoticeAction::new(tl!("Upload again")).part("again"));
            }
            if notice.show(ui).action == Some(0)
                && let Some(path) = again
            {
                *todo = Some(Do::Again(path.clone()));
            }
        }
        None => {}
    }
}

/// Title, description, words and who may see the video.
fn form(app: &mut FilmcraftApp, ui: &mut egui::Ui, todo: &mut Option<Do>) {
    let credits = credits(app).filter(|credits| !app.ui.export.youtube.description.contains(credits.as_str()));
    let draft = &mut app.ui.export.youtube;
    Field::new(tl!("Title on YouTube")).layout(FieldLayout::Above).show(ui, |ui, _| {
        TextField::new(tl!("Title on YouTube"), Bind::bound(&mut draft.title))
            .limit(youtube::MAX_TITLE)
            .sizing(Sizing::FillWidth)
            .automation_key("export.youtube.title")
            .show(ui);
    });
    Field::new(tl!("Description")).layout(FieldLayout::Above).show(ui, |ui, _| {
        TextField::new(tl!("Description"), Bind::bound(&mut draft.description))
            .lines(5)
            .limit(youtube::MAX_DESCRIPTION)
            .sizing(Sizing::FillWidth)
            .automation_key("export.youtube.description")
            .show(ui);
    });
    if let Some(credits) = credits {
        let shown = Notice::new(Tone::Warn, tl!("Some of your music asks you to name its maker in the description."))
            .layout(NoticeLayout::Inline)
            .action(NoticeAction::new(tl!("Add the names")).part("add"))
            .automation_key("export.youtube.credits")
            .show(ui);
        if shown.action == Some(0) {
            *todo = Some(Do::Credits(credits));
        }
    }
    Field::new(tl!("Search words, with commas between them")).layout(FieldLayout::Above).show(ui, |ui, _| {
        TextField::new(tl!("Search words, with commas between them"), Bind::bound(&mut draft.tags))
            .limit(youtube::MAX_TAGS)
            .sizing(Sizing::FillWidth)
            .automation_key("export.youtube.tags")
            .show(ui);
    });
    let audiences = [
        Entry::new(Audience::Private, tl!("Only me")),
        Entry::new(Audience::Unlisted, tl!("Everyone with the link")),
        Entry::new(Audience::Public, tl!("Everyone")),
    ];
    Field::new(tl!("Who can see it")).layout(FieldLayout::Above).show(ui, |ui, _| {
        Select::new(tl!("Who can see it"), Bind::bound(&mut draft.audience), &audiences)
            .sizing(Sizing::FillWidth)
            .automation_key("export.youtube.audience")
            .show(ui);
    });
    Checkbox::new(Bind::bound(&mut draft.made_for_kids)).label(tl!("This video is made for children")).automation_key("export.youtube.kids").show(ui);
}

/// The set-up at Google, or who is signed in.
fn connection(app: &mut FilmcraftApp, ui: &mut egui::Ui, todo: &mut Option<Do>) {
    let state = &mut app.youtube;
    let (registered, signed_in, waiting) = (state.account.registration.is_some(), state.account.signed_in(), state.signing_in.is_some());
    let title = if signed_in { tl!("Connected to YouTube") } else { tl!("Upload without leaving YeluFilm") };
    Section::new(title).quiet_header().open(Bind::bound(&mut state.set_up_open)).automation_key("export.youtube.setUp").show(ui, |ui, _| {
        Stack::new().fill_width().gap(Gap::Row).show(ui, |ui, _| {
            if signed_in {
                note(ui, tl!("Google may ask you to sign in again after a week."));
                if wide(tl!("Sign out"), "signOut").show(ui).clicked() {
                    *todo = Some(Do::SignOut);
                }
            } else if waiting {
                note(ui, tl!("Your web browser is open. Choose your account there and give YeluFilm permission to upload videos."));
                if wide(tl!("Cancel"), "stopSignIn").show(ui).clicked() {
                    *todo = Some(Do::StopSignIn);
                }
            } else if registered {
                note(ui, tl!("Step 3. Sign in with the Google account of your channel. YeluFilm may then only upload videos."));
                if wide(tl!("Sign in to YouTube"), "signIn").variant(Variant::PRIMARY).show(ui).clicked() {
                    *todo = Some(Do::SignIn);
                }
            } else {
                note(ui, tl!("You set this up once. It is free."));
                note(ui, tl!("Step 1. Open Google's page. Make a project, turn on YouTube Data API v3 and make a client of the type Desktop app."));
                if wide(tl!("Show me every step"), "steps").icon(IconId::new("chat")).show(ui).clicked() {
                    *todo = Some(Do::Explain);
                }
                if wide(tl!("Open Google's page"), "console").show(ui).clicked() {
                    *todo = Some(Do::Visit(youtube::CONSOLE.into()));
                }
                note(ui, tl!("Step 2. Choose the file you downloaded there."));
                if wide(tl!("Choose the file…"), "choose").icon(IconId::new("folder")).show(ui).clicked() {
                    *todo = Some(Do::Choose);
                }
            }
            if registered
                && !waiting
                && Button::new(tl!("Remove the connection"))
                    .variant(Variant::GHOST)
                    .size(ControlSize::Sm)
                    .automation_key("export.youtube.forget")
                    .show(ui)
                    .clicked()
            {
                *todo = Some(Do::Forget);
            }
            note(ui, tl!("Your sign-in is kept in a file in your YeluFilm data folder, never in a project. By uploading you agree to YouTube's terms."));
            Row::new().fill_width().wrap(true).show(ui, |ui, _| {
                for (label, key, url) in [
                    (tl!("YouTube's terms"), "terms", youtube::TERMS),
                    (tl!("Google's privacy policy"), "privacy", youtube::GOOGLE_PRIVACY),
                    (tl!("Permissions at Google"), "permissions", youtube::PERMISSIONS),
                ] {
                    if Button::new(label)
                        .variant(Variant::GHOST)
                        .size(ControlSize::Sm)
                        .tooltip(url)
                        .automation_key(format!("export.youtube.{key}"))
                        .show(ui)
                        .clicked()
                    {
                        *todo = Some(Do::Visit(url.into()));
                    }
                }
            });
        });
    });
}

fn act(app: &mut FilmcraftApp, ctx: &egui::Context, todo: Do) {
    let failed = |app: &mut FilmcraftApp, failure| app.youtube.outcome = Some(Outcome::Failed(failure, None));
    match todo {
        Do::Explain => {
            app.ui.help.open = true;
            app.ui.help.topic = Some("youtube".into());
        }
        Do::Visit(url) => crate::links::open(app, ctx, &url),
        Do::Choose => app.pick_ui(craft::host::PickRequest::open("google-registration").filter("JSON", &["json"]), move |app, picked| {
            let Some(path) = picked.first_path() else { return };
            match Registration::from_file(path.as_ref()).and_then(|registration| app.youtube.account.register(registration)) {
                Ok(()) => app.youtube.outcome = None,
                Err(failure) => failed(app, failure),
            }
        }),
        Do::SignIn => {
            let Some(registration) = app.youtube.account.registration.clone() else { return };
            let words = youtube::Words {
                done: tl!("YeluFilm may upload to YouTube now. You can close this page.").to_string(),
                refused: tl!("YeluFilm did not get permission. You can close this page.").to_string(),
            };
            let progress = Arc::new(Progress::default());
            let (tell, address) = channel();
            let (shared, ctx) = (progress.clone(), ctx.clone());
            let wake = ctx.clone();
            let open = move |url| {
                let _ = tell.send(url);
                wake.request_repaint();
            };
            let answer = filmcraft_online::run(move || youtube::sign_in(&registration, &words, &shared, open), move || ctx.request_repaint());
            app.youtube.outcome = None;
            app.youtube.signing_in = Some((answer, address, progress));
        }
        Do::StopSignIn => {
            if let Some((_, _, progress)) = &app.youtube.signing_in {
                progress.stop();
            }
        }
        Do::SignOut | Do::Forget => {
            let ended = if matches!(todo, Do::Forget) { app.youtube.account.forget() } else { app.youtube.account.sign_out() };
            app.youtube.outcome = None;
            match ended {
                // Google hears of it when it can be reached; here it is gone at once
                Ok(Some(session)) => drop(filmcraft_online::run(move || youtube::revoke(session), || {})),
                Ok(None) => {}
                Err(failure) => failed(app, failure),
            }
        }
        Do::StopUpload => {
            if let Some((_, progress)) = &app.youtube.uploading {
                progress.stop();
            }
        }
        Do::Again(path) => upload(app, ctx, path),
        Do::Credits(credits) => {
            let description = &mut app.ui.export.youtube.description;
            if !description.trim().is_empty() {
                description.push_str("\n\n");
            }
            description.push_str(&credits);
        }
    }
}
