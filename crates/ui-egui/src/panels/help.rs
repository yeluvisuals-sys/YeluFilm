//! The Help column at the window's end edge: ask how to do something and get the steps, a button that shows the place
//! in YeluFilm, and a YouTube search for the technique. It works offline ([`crate::help`]). With an Anthropic API key
//! of one's own, a question can also go to Claude, which answers it and may suggest one YouTube video
//! (`filmcraft-assistant`, desktop only).
//!
//! Automation ids: `help.query`, `help.topic.<id>`, `help.show`, `help.youtube`, `help.back`, `help.ai.*`.

use craft::behavior::IconId;
use craft::theme::{ControlSize, Variant};
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Gap, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Shade, Text};
use craft::ui::layout_components::Stack;
use craft::ui::primitives::HAlign;
use craft::ui::sections::{HeaderAction, Panel};
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::FilmcraftApp;
use crate::help::{self, Topic};

/// The column's width in points.
pub(crate) const WIDTH: f32 = 340.0;
/// How many answers a question shows.
const MAX_RESULTS: usize = 5;
/// The topics offered before anything is typed.
const FIRST_TOPICS: usize = 8;

/// What the Help column shows (UI state, so agents can read and set it).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HelpUi {
    pub open: bool,
    pub query: String,
    /// The topic whose steps show.
    pub topic: Option<String>,
}

/// Opens the Help column, or closes it when it shows.
pub(crate) fn toggle(app: &mut FilmcraftApp) {
    app.ui.help.open = !app.ui.help.open;
}

enum Action {
    Open(&'static Topic),
    Back,
    Show(&'static Topic),
    Visit(String),
}

/// Shows the column in the room of `ui`.
pub(crate) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let mut action = None;
    let out = Panel::new(tl!("Help")).titled().actions([HeaderAction::Close]).automation_key("help").show(ui, |ui, _| {
        Stack::new().fill_width().gap(Gap::Section).show(ui, |ui, _| {
            let before = app.ui.help.query.clone();
            TextField::search(tl!("How do I…"), Bind::bound(&mut app.ui.help.query))
                .placeholder(tl!("What do you want to do?"))
                .sizing(Sizing::FillWidth)
                .automation_key("help.query")
                .show(ui);
            if app.ui.help.query != before {
                app.ui.help.topic = None;
            }
            let open = app.ui.help.topic.as_deref().and_then(|id| help::TOPICS.iter().find(|topic| topic.id == id));
            action = match open {
                Some(topic) => answer(app, ui, topic),
                None => results(app, ui),
            };
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(url) = assistant::show(app, ui) {
                action = Some(Action::Visit(url));
            }
        });
    });
    if out.closed.is_some() {
        app.ui.help.open = false;
    }
    match action {
        Some(Action::Open(topic)) => app.ui.help.topic = Some(topic.id.clone()),
        Some(Action::Back) => app.ui.help.topic = None,
        Some(Action::Show(topic)) => show_place(app, &ctx, topic),
        Some(Action::Visit(url)) => crate::links::open(app, &ctx, &url),
        None => {}
    }
}

/// Runs the topic's command, in the editor for one that works on a project's panels.
fn show_place(app: &mut FilmcraftApp, ctx: &egui::Context, topic: &Topic) {
    if topic.action.starts_with("window.") && app.project_open() {
        app.set_mode(crate::state::Mode::Edit);
    }
    if let Err(error) = crate::menus::invoke(app, ctx, &topic.action, json!({})) {
        app.ui.status = error;
    }
}

/// The topics that fit the question, or the first ones while nothing is typed.
fn results(app: &FilmcraftApp, ui: &mut egui::Ui) -> Option<Action> {
    let query = app.ui.help.query.trim();
    let found: Vec<&'static Topic> =
        if query.is_empty() { help::TOPICS.iter().take(FIRST_TOPICS).collect() } else { help::search(query).into_iter().take(MAX_RESULTS).collect() };
    let mut action = None;
    let caption = if query.is_empty() {
        tl!("Often asked")
    } else if found.is_empty() {
        tl!("No built-in answer for this. Try other words, or look on YouTube.")
    } else {
        tl!("Answers")
    };
    Stack::new().fill_width().gap(Gap::Tight).show(ui, |ui, _| {
        Text::new(caption).role(TypeRole::Caption).shade(Shade::Muted).show(ui);
        for topic in found.iter().copied() {
            if Button::new(topic.words().title.clone())
                .variant(Variant::GHOST)
                .align(HAlign::Start)
                .sizing(Sizing::FillWidth)
                .automation_key(format!("help.topic.{}", topic.id))
                .show(ui)
                .clicked()
            {
                action = Some(Action::Open(topic));
            }
        }
    });
    if !query.is_empty()
        && Button::new(tl!("Search on YouTube")).icon(IconId::new("play_filled")).sizing(Sizing::FillWidth).automation_key("help.youtube").show(ui).clicked()
    {
        action = Some(Action::Visit(help::youtube_search(query)));
    }
    action
}

/// One topic: its steps, the place it happens and a video search.
fn answer(app: &FilmcraftApp, ui: &mut egui::Ui, topic: &'static Topic) -> Option<Action> {
    let mut action = None;
    Stack::new().fill_width().gap(Gap::Row).show(ui, |ui, _| {
        if Button::new(tl!("All topics"))
            .icon(IconId::new("chevron_left"))
            .variant(Variant::GHOST)
            .size(ControlSize::Sm)
            .automation_key("help.back")
            .show(ui)
            .clicked()
        {
            action = Some(Action::Back);
        }
        Text::new(topic.words().title.clone()).role(TypeRole::BodyLarge).sizing(Sizing::FillWidth).show(ui);
        for (at, step) in help::steps(app, topic).into_iter().enumerate() {
            Text::new(format!("{}. {step}", at + 1)).sizing(Sizing::FillWidth).show(ui);
        }
    });
    Stack::new().fill_width().gap(Gap::Tight).show(ui, |ui, _| {
        // A command that acts on a project has nothing to show without one.
        let enabled = app.project_open() || crate::menus::runs_without_project(&topic.action);
        if Button::new(tl!("Show me"))
            .variant(Variant::PRIMARY)
            .enabled(enabled)
            .sizing(Sizing::FillWidth)
            .tooltip(help::command_text(app, &topic.action))
            .automation_key("help.show")
            .show(ui)
            .clicked()
        {
            action = Some(Action::Show(topic));
        }
        if Button::new(tl!("Watch videos about this"))
            .icon(IconId::new("play_filled"))
            .sizing(Sizing::FillWidth)
            .automation_key("help.youtube")
            .show(ui)
            .clicked()
        {
            action = Some(Action::Visit(topic.video_search()));
        }
    });
    action
}

/// Asking Claude: off until the person saves an API key of their own, and each question is sent only by its button.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod assistant {
    use std::sync::mpsc::{Receiver, TryRecvError};

    use craft::theme::variant::Tone;
    use craft::ui::notices::{Notice, NoticeLayout};
    use craft::ui::sections::Section;
    use filmcraft_assistant::{Answer, Failure, KeyStore, Question};

    use super::*;

    /// Where a person makes an API key.
    const KEYS_URL: &str = "https://platform.claude.com/settings/keys";

    /// The conversation's state. It stays out of [`HelpUi`], which agents read: the typed key is a secret.
    pub(crate) struct Assistant {
        store: KeyStore,
        key: Option<String>,
        /// The key being typed, while the set-up shows.
        draft: Option<String>,
        waiting: Option<Receiver<Result<Answer, Failure>>>,
        answer: Option<Result<Answer, Failure>>,
        open: bool,
    }

    impl Assistant {
        /// Reads the key saved in `dir`; `None` for a session that keeps nothing.
        pub(crate) fn new(dir: Option<&std::path::Path>) -> Self {
            let store = KeyStore::new(dir);
            let key = store.load();
            Self { store, key, draft: None, waiting: None, answer: None, open: true }
        }

        fn poll(&mut self) {
            let Some(waiting) = &self.waiting else { return };
            match waiting.try_recv() {
                Ok(answer) => self.answer = Some(answer),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.answer = Some(Err(Failure::Incomplete)),
            }
            self.waiting = None;
        }
    }

    fn failure_text(failure: &Failure) -> String {
        match failure {
            Failure::BadKey => tl!("Anthropic does not accept this API key. Turn the assistant off and save a new key.").to_string(),
            Failure::Busy => tl!("Claude is busy, or your account has no credit left. Try again in a moment.").to_string(),
            Failure::Offline => tl!("No connection to Claude. Check your internet and try again.").to_string(),
            Failure::Declined => tl!("Claude can't help with this question.").to_string(),
            Failure::Incomplete => tl!("The answer did not arrive whole. Ask again, perhaps in other words.").to_string(),
            Failure::Other(message) => tlf!("Claude could not answer: {message}", message = message),
        }
    }

    /// Shows the assistant's section; returns an address to open.
    pub(super) fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) -> Option<String> {
        app.assistant.poll();
        let mut visit = None;
        let (mut ask, mut save, mut forget) = (false, false, false);
        let has_question = !app.ui.help.query.trim().is_empty();
        let state = &mut app.assistant;
        Section::new(tl!("Ask Claude")).quiet_header().open(Bind::bound(&mut state.open)).automation_key("help.ai").show(ui, |ui, _| {
            Stack::new().fill_width().gap(Gap::Row).show(ui, |ui, _| {
                if state.key.is_none() {
                    note(ui, tl!("Claude can answer questions the built-in help does not know, and suggest a video. You need your own Anthropic API key; each answer costs a little on that account."));
                    if let Some(draft) = &mut state.draft {
                        TextField::new(tl!("API key"), Bind::bound(draft)).masked().sizing(Sizing::FillWidth).automation_key("help.ai.key").show(ui);
                        note(ui, tl!("Your question, the topics that fit it and the list of YeluFilm's commands go to Anthropic, which keeps them for up to 30 days. Your project and footage stay on this computer. The key is kept in a file in your YeluFilm data folder."));
                        save = Button::new(tl!("Save key")).variant(Variant::PRIMARY).enabled(!draft.trim().is_empty()).sizing(Sizing::FillWidth)
                            .automation_key("help.ai.save").show(ui).clicked();
                        if Button::new(tl!("Get an API key")).sizing(Sizing::FillWidth).tooltip(KEYS_URL).automation_key("help.ai.getKey").show(ui).clicked() {
                            visit = Some(KEYS_URL.to_string());
                        }
                    } else if Button::new(tl!("Turn on")).sizing(Sizing::FillWidth).automation_key("help.ai.turnOn").show(ui).clicked() {
                        state.draft = Some(String::new());
                    }
                    return;
                }
                let waiting = state.waiting.is_some();
                ask = Button::new(if waiting { tl!("Claude is looking it up…") } else { tl!("Ask Claude this question") })
                    .icon(IconId::new("chat")).enabled(has_question && !waiting).sizing(Sizing::FillWidth).automation_key("help.ai.ask").show(ui).clicked();
                match &state.answer {
                    Some(Ok(answer)) => {
                        Text::new(answer.text.clone()).sizing(Sizing::FillWidth).show(ui);
                        if let Some(video) = &answer.video
                            && Button::new(video.title.clone()).icon(IconId::new("play_filled")).sizing(Sizing::FillWidth)
                                .tooltip(video.url()).automation_key("help.ai.video").show(ui).clicked()
                        {
                            visit = Some(video.url());
                        }
                        note(ui, tl!("Claude can make mistakes."));
                    }
                    Some(Err(failure)) => {
                        Notice::new(Tone::Warn, failure_text(failure)).layout(NoticeLayout::Inline).automation_key("help.ai.failure").show(ui);
                    }
                    None if !has_question => note(ui, tl!("Type your question at the top first.")),
                    None => {}
                }
                forget = Button::new(tl!("Turn off and remove key")).variant(Variant::GHOST).size(ControlSize::Sm).automation_key("help.ai.turnOff").show(ui).clicked();
            });
        });
        if save && let Some(key) = app.assistant.draft.take() {
            match app.assistant.store.save(&key) {
                Ok(()) => app.assistant.key = Some(key.trim().to_string()),
                Err(error) => {
                    app.ui.status = tlf!("The key could not be saved: {error}", error = error);
                    app.assistant.draft = Some(key);
                }
            }
        }
        if forget {
            match app.assistant.store.remove() {
                Ok(()) => (app.assistant.key, app.assistant.answer, app.assistant.waiting) = (None, None, None),
                Err(error) => app.ui.status = tlf!("The key could not be removed: {error}", error = error),
            }
        }
        if ask {
            start(app, ui.ctx());
        }
        visit
    }

    fn note(ui: &mut egui::Ui, text: &'static str) {
        Text::new(text).role(TypeRole::Caption).shade(Shade::Muted).sizing(Sizing::FillWidth).show(ui);
    }

    /// Sends the question.
    fn start(app: &mut FilmcraftApp, ctx: &egui::Context) {
        let Some(key) = app.assistant.key.clone() else { return };
        let text = app.ui.help.query.trim().to_string();
        let topics = help::search(&text).into_iter().take(3).map(|topic| format!("{}\n{}", topic.words().title, help::steps(app, topic).join("\n")));
        let code = crate::i18n::code(crate::i18n::lang());
        let question = Question {
            topics: topics.collect::<Vec<_>>().join("\n\n"),
            language: crate::i18n::LANGUAGES.iter().find(|(id, _)| *id == code).map_or("English", |(_, name)| name).to_string(),
            commands: help::command_list(app),
            text,
        };
        let ctx = ctx.clone();
        app.assistant.answer = None;
        app.assistant.waiting = Some(filmcraft_assistant::ask(key, question, move || ctx.request_repaint()));
    }
}
