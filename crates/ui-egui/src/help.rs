//! The built-in help topics and their search. `help/topics.json` holds each topic in Dutch and English: what it is
//! about, the steps, a command that shows it, and what to look for on YouTube. The steps name commands, panels and
//! labels by placeholder, so a topic always shows the real menu, the shortcut in use and the interface's own words:
//!
//! - `{cmd:sequence.addEdit}`: the command's menu path and shortcut
//! - `{panel:EssentialSound}`: the panel's title, with the Window menu the first time a topic names it
//! - `{t:Exposure}`: a label, translated

use std::sync::LazyLock;

use serde::Deserialize;

use crate::dock::PanelKind;
use crate::i18n::{lang, t};

/// The words of one topic in one language.
#[derive(Debug, Deserialize)]
pub(crate) struct Words {
    pub title: String,
    pub steps: Vec<String>,
}

/// What to search for on YouTube, in each language.
#[derive(Debug, Deserialize)]
struct Search {
    nl: String,
    en: String,
}

/// One how-to.
#[derive(Debug, Deserialize)]
pub(crate) struct Topic {
    pub id: String,
    /// The command that opens or does what the topic is about.
    pub action: String,
    youtube: Search,
    /// Words people use for this, in both languages.
    keywords: String,
    nl: Words,
    en: Words,
}

/// The topics have Dutch words, shown when the interface is Dutch; every other language shows the English ones.
fn dutch() -> bool {
    crate::i18n::code(lang()) == "nl"
}

impl Topic {
    /// The topic in the interface language.
    pub(crate) fn words(&self) -> &Words {
        if dutch() { &self.nl } else { &self.en }
    }

    /// The YouTube search that shows this technique.
    pub(crate) fn video_search(&self) -> String {
        youtube_search(if dutch() { &self.youtube.nl } else { &self.youtube.en })
    }
}

/// Every topic, the most asked first.
pub(crate) static TOPICS: LazyLock<Vec<Topic>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("help/topics.json")).unwrap_or_else(|error| {
        log::error!("help topics: {error}");
        Vec::new()
    })
});

/// The address of YouTube's results for `query`.
pub(crate) fn youtube_search(query: &str) -> String {
    let query: String = url::form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
    format!("https://www.youtube.com/results?search_query={query}")
}

/// Words that say nothing about what is asked, in Dutch and English.
const STOP_WORDS: &[&str] = &[
    "aan",
    "add",
    "al",
    "als",
    "bij",
    "can",
    "dan",
    "dat",
    "de",
    "den",
    "die",
    "dit",
    "do",
    "does",
    "doe",
    "een",
    "en",
    "er",
    "for",
    "from",
    "gaan",
    "ga",
    "heb",
    "het",
    "hoe",
    "how",
    "i",
    "iets",
    "ik",
    "in",
    "is",
    "it",
    "je",
    "kan",
    "kun",
    "maak",
    "make",
    "maken",
    "me",
    "mijn",
    "moet",
    "my",
    "naar",
    "of",
    "om",
    "on",
    "op",
    "or",
    "te",
    "the",
    "this",
    "to",
    "toevoegen",
    "van",
    "video",
    "voor",
    "want",
    "wat",
    "we",
    "what",
    "wil",
    "with",
    "yelufilm",
    "you",
    "zet",
    "zetten",
];

/// `text` in lower case without accents, split into words.
fn words(text: &str) -> Vec<String> {
    let plain: String = text.to_lowercase().chars().map(unaccented).collect();
    plain.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// The letter without its accent, for the letters Dutch and English use.
fn unaccented(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ä' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        _ => c,
    }
}

/// How well the typed `word` fits a topic's `term`: 3 for the same word, 2 for the start of it (still being typed),
/// 1 for another form of it ("knippen", "knipt"), 0 for none.
fn fit(word: &str, term: &str) -> u32 {
    let common = word.chars().zip(term.chars()).take_while(|(a, b)| a == b).count();
    let (len, term_len) = (word.chars().count(), term.chars().count());
    if word == term {
        3
    } else if len >= 3 && common == len {
        2
    } else if common >= 4 && common + 3 >= len.max(term_len) {
        1
    } else {
        0
    }
}

/// The topics that fit `query`, best first. An empty query, or one of only [`STOP_WORDS`], finds none. A word few topics
/// have ("ruis") weighs more than one many have ("verwijderen").
pub(crate) fn search(query: &str) -> Vec<&'static Topic> {
    let mut asked = words(query);
    asked.retain(|w| !STOP_WORDS.contains(&w.as_str()));
    let mut found: Vec<(u32, &Topic)> = TOPICS.iter().map(|topic| (0, topic)).collect();
    for word in &asked {
        let fits: Vec<u32> = TOPICS.iter().map(|topic| topic_fit(topic, word)).collect();
        let sharing = fits.iter().filter(|fit| **fit > 3).count();
        let weight = 60 / (u32::try_from(sharing).unwrap_or(u32::MAX).saturating_add(4));
        for ((score, _), fit) in found.iter_mut().zip(fits) {
            *score += fit * weight.max(1);
        }
    }
    found.retain(|(score, _)| *score > 0);
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    // Weak matches beside a strong one only distract.
    let best = found.first().map_or(0, |(score, _)| *score);
    found.into_iter().filter(|(score, _)| score * 2 >= best).map(|(_, topic)| topic).collect()
}

/// How well `word` fits `topic`: its title and keywords count four times as much as its steps.
fn topic_fit(topic: &Topic, word: &str) -> u32 {
    let best = |text: &str| words(text).iter().map(|term| fit(word, term)).max().unwrap_or(0);
    let named = [&topic.nl.title, &topic.en.title, &topic.keywords].into_iter().map(|text| best(text)).max().unwrap_or(0);
    let steps = topic.nl.steps.iter().chain(&topic.en.steps).map(|step| best(step)).max().unwrap_or(0);
    (named * 4).max(steps)
}

/// A command's label and menu path in English, from the tables that hold every command.
fn command(id: &str) -> Option<(&'static str, &'static [&'static str])> {
    if let Some(spec) = filmcraft_engine::command_specs().iter().find(|c| c.id == id) {
        return Some((spec.label, spec.menu));
    }
    crate::menus::UI_COMMANDS.iter().chain(crate::panels::keyboard::COMMANDS).find(|c| c.id == id).map(|c| (c.label, c.menu))
}

/// The panel a `window.panel.<Kind>` command opens.
#[cfg(test)]
fn panel_of(id: &str) -> Option<PanelKind> {
    PanelKind::ALL.iter().copied().find(|p| crate::menus::panel_command_id(*p) == id)
}

/// Whether `id` names a command or a panel.
#[cfg(test)]
pub(crate) fn known(id: &str) -> bool {
    command(id).is_some() || panel_of(id).is_some() || crate::state::Tool::ALL.iter().any(|tool| tool.command_id() == id)
}

/// A command as the steps name it: "Sequence › Add Edit (Ctrl+K)", in the interface language.
pub(crate) fn command_text(app: &crate::FilmcraftApp, id: &str) -> String {
    let (label, menu) = match command(id) {
        Some(found) => found,
        None => match crate::state::Tool::ALL.iter().find(|tool| tool.command_id() == id) {
            Some(tool) => (tool.label(), [].as_slice()),
            None => (id, [].as_slice()),
        },
    };
    let mut text: Vec<&str> = menu.iter().map(|part| t(part)).collect();
    text.push(t(label).trim_end_matches('…'));
    let text = text.join(" › ");
    match app.session.shortcuts.display(id) {
        Some(keys) => format!("{text} ({keys})"),
        None => text,
    }
}

/// `step` with its placeholders filled in. `named` holds the panels this topic already named.
fn fill(app: &crate::FilmcraftApp, step: &str, named: &mut Vec<PanelKind>) -> String {
    let mut out = String::new();
    let mut rest = step;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, tail)) = after.split_once('}') else {
            rest = after;
            break;
        };
        if let Some(id) = name.strip_prefix("cmd:") {
            out.push_str(&command_text(app, id));
        } else if let Some(kind) = name.strip_prefix("panel:").and_then(PanelKind::from_name) {
            out.push_str(t(kind.title()));
            if !named.contains(&kind) {
                out.push_str(&format!(" ({} › {})", t("Window"), t(crate::menus::panel_menu_label(kind))));
                named.push(kind);
            }
        } else if let Some(label) = name.strip_prefix("t:") {
            out.push_str(t(label));
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// The topic's steps as they show.
pub(crate) fn steps(app: &crate::FilmcraftApp, topic: &Topic) -> Vec<String> {
    let mut named = Vec::new();
    topic.words().steps.iter().map(|step| fill(app, step, &mut named)).collect()
}

/// Every command with its menu and shortcut, one a line, for the assistant.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn command_list(app: &crate::FilmcraftApp) -> String {
    let engine = filmcraft_engine::command_specs().iter().map(|c| (c.id, c.menu));
    let ui = crate::menus::UI_COMMANDS.iter().chain(crate::panels::keyboard::COMMANDS).map(|c| (c.id, c.menu));
    let commands = engine.chain(ui).filter(|(_, menu)| !menu.is_empty()).map(|(id, _)| command_text(app, id));
    let panels = PanelKind::ALL.iter().map(|p| format!("{} › {}", t("Window"), t(crate::menus::panel_menu_label(*p))));
    commands.chain(panels).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_placeholder_names_something_that_exists() {
        assert!(TOPICS.len() > 20);
        for topic in TOPICS.iter() {
            assert!(known(&topic.action), "{}: no command {}", topic.id, topic.action);
            for step in topic.nl.steps.iter().chain(&topic.en.steps) {
                for name in step.split('{').skip(1).filter_map(|part| part.split_once('}')).map(|(name, _)| name) {
                    let found = match name.split_once(':') {
                        Some(("cmd", id)) => known(id),
                        Some(("panel", kind)) => PanelKind::from_name(kind).is_some(),
                        Some(("t", label)) => !label.is_empty(),
                        _ => false,
                    };
                    assert!(found, "{}: {{{name}}} names nothing", topic.id);
                }
            }
        }
    }

    #[test]
    fn everyday_questions_find_their_topic_in_both_languages() {
        for (question, id) in [
            ("hoe knip ik een clip?", "cut"),
            ("How do I cut a clip", "cut"),
            ("ondertiteling toevoegen", "captions"),
            ("muziek zachter als iemand praat", "ducking"),
            ("slow motion", "speed"),
            ("greenscreen", "greenscreen"),
            ("mijn video hapert", "slow"),
            ("exporteren voor youtube", "export"),
            ("video voor TikTok", "vertical"),
            ("overgang tussen twee clips", "transition"),
            ("ruis verwijderen", "sound"),
            ("tekst in beeld", "title"),
        ] {
            assert_eq!(search(question).first().map(|topic| topic.id.as_str()), Some(id), "{question}");
        }
        assert!(search("hoe kan ik").is_empty());
        assert!(search("xyzzy").is_empty());
    }

    #[test]
    fn a_youtube_search_keeps_its_words_out_of_the_address_syntax() {
        assert!(youtube_search("a&b #1").ends_with("=a%26b+%231"));
    }
}
