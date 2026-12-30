//! YeluFilm's optional AI help. [`ask`] sends one question with YeluFilm's own command list to Claude and gives back
//! an answer and, when the web search found one, a YouTube video. Nothing is sent before the person turned it on by
//! saving their own API key ([`KeyStore`]); the offline help (`filmcraft-ui-egui`'s `help` module) needs none of this.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

mod key;
mod video;

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use anthropic::types::beta::messages::{
    BetaCacheControl, BetaContentBlock, BetaEffortLevel, BetaFallbacksParam, BetaMessage, BetaMessageParam, BetaOutputConfig, BetaStopReason,
    BetaTextBlockParam, BetaWebSearchTool20260318, BetaWebSearchToolResultBlockContent, MessageCreateParams,
};
use anthropic::{ApiErrorKind, CallError, Client};

pub use key::KeyStore;
pub use video::{Video, youtube_id};

/// The model that answers.
const MODEL: &str = "claude-opus-5-6";
/// How often a turn the API paused is continued before the help gives up.
const MAX_TURNS: usize = 5;
/// How many web searches one question may use.
const MAX_SEARCHES: i64 = 3;
/// The longest question sent, in characters.
pub const MAX_QUESTION: usize = 2000;

/// What the person asked, and what the answer may rely on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    /// The interface language's own name, which the answer is written in ("Nederlands").
    pub language: String,
    /// The app's commands with their menus and shortcuts, one a line.
    pub commands: String,
    /// The built-in help topics that fit the question best.
    pub topics: String,
}

/// Claude's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    /// A video the web search really returned; never an address the model wrote from memory.
    pub video: Option<Video>,
}

/// Why there is no answer. The interface words each one in its language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The API refused the key.
    BadKey,
    /// The account's limit or credit is used up, or the service is busy.
    Busy,
    /// No connection, or no answer in time.
    Offline,
    /// The model declined the question.
    Declined,
    /// The answer was cut off or empty.
    Incomplete,
    /// Anything else, as the service words it.
    Other(String),
}

/// Asks on a thread of its own; the answer arrives on the receiver, and `wake` runs after it was sent.
pub fn ask(key: String, question: Question, wake: impl FnOnce() + Send + 'static) -> Receiver<Result<Answer, Failure>> {
    let (tx, rx) = channel();
    let thread_tx = tx.clone();
    let spawned = std::thread::Builder::new().name("yelufilm-assistant".into()).spawn(move || {
        let _ = thread_tx.send(run(&key, &question));
        wake();
    });
    if let Err(error) = spawned {
        let _ = tx.send(Err(Failure::Other(error.to_string())));
    }
    rx
}

fn run(key: &str, question: &Question) -> Result<Answer, Failure> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| Failure::Other(e.to_string()))?;
    let client = Client::builder().api_key(key).timeout(Duration::from_secs(120)).max_retries(1).build().map_err(|e| Failure::Other(e.to_string()))?;
    runtime.block_on(answer(&client, question))
}

/// The instructions, the same for every question in one language, so they are cached.
fn instructions(question: &Question) -> String {
    format!(
        "You are the help of YeluFilm, a desktop video editor for cutting, colour and sound. Answer how-to questions about YeluFilm.\n\
         - Write in {language}, in plain words for someone who is not a specialist. No headings, no bold, no tables.\n\
         - Give at most 6 short numbered steps, one a line, then at most one tip.\n\
         - Name only menus, commands and shortcuts from the list below or from the help topics. If YeluFilm has no command for it, say so and give the \
         nearest way that does exist.\n\
         - Then search the web once for a YouTube video that shows the technique (YeluFilm is new, so a general editing tutorial is fine), preferably in \
         {language}. If a search result fits, end with one last line: VIDEO: <its address, exactly as in the result>. If none fits, leave that line out.\n\
         - If the question is not about making or editing video, say in one sentence that you only help with YeluFilm.\n\n\
         YeluFilm's commands (name | menu | shortcut):\n{commands}",
        language = question.language,
        commands = question.commands,
    )
}

fn request(question: &Question) -> MessageCreateParams {
    let text: String = question.text.chars().take(MAX_QUESTION).collect();
    let asked = if question.topics.is_empty() { text } else { format!("{text}\n\nHelp topics that may fit:\n{}", question.topics) };
    MessageCreateParams::new(MODEL, [BetaMessageParam::user(asked)], 16000)
        .system([BetaTextBlockParam::new(instructions(question)).cache_control(BetaCacheControl::ephemeral())])
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low))
        .add_tool(BetaWebSearchTool20260318::new().max_uses(MAX_SEARCHES))
        .add_beta("server-side-fallback-2026-07-01")
        .fallbacks(BetaFallbacksParam::Default)
}

async fn answer(client: &Client, question: &Question) -> Result<Answer, Failure> {
    let mut params = request(question);
    let mut found = Vec::new();
    let mut text = String::new();
    for _ in 0..MAX_TURNS {
        let mut reply = client.beta().messages().create(&params).await.map_err(failure)?;
        collect(&reply, &mut found, &mut text);
        match &reply.stop_reason {
            Some(BetaStopReason::PauseTurn) => {
                if let Some(container) = &reply.container {
                    params = params.container(container.id.clone());
                }
                // The API rejects empty text blocks in a request.
                reply.content.retain(|block| !matches!(block, BetaContentBlock::Text(t) if t.text.is_empty()));
                params = params.add_message(reply);
            }
            Some(BetaStopReason::Refusal) => return Err(Failure::Declined),
            Some(BetaStopReason::EndTurn | BetaStopReason::StopSequence) => return finish(&text, &found),
            _ => return Err(Failure::Incomplete),
        }
    }
    Err(Failure::Incomplete)
}

/// Adds what `reply` holds: its text, and the YouTube videos its searches returned.
fn collect(reply: &BetaMessage, found: &mut Vec<Video>, text: &mut String) {
    for block in &reply.content {
        match block {
            // What the model that refused wrote before the fallback took over is not part of the answer.
            BetaContentBlock::Fallback(_) => text.clear(),
            BetaContentBlock::Text(block) => text.push_str(&block.text),
            // A failed search leaves the answer without a video.
            BetaContentBlock::WebSearchToolResult(block) => {
                if let BetaWebSearchToolResultBlockContent::Results(results) = &block.content {
                    found.extend(results.iter().filter_map(|r| Video::from_result(&r.url, &r.title)));
                }
            }
            _ => {}
        }
    }
}

/// The answer of the whole turn: the text without its `VIDEO:` line, and the video that line names if a search
/// returned it.
fn finish(text: &str, found: &[Video]) -> Result<Answer, Failure> {
    let mut named = None;
    let mut lines = Vec::new();
    for line in text.lines() {
        match line.trim().strip_prefix("VIDEO:") {
            Some(address) => named = youtube_id(address.trim()),
            None => lines.push(line.trim_end()),
        }
    }
    let text = lines.join("\n").trim().to_string();
    if text.is_empty() {
        return Err(Failure::Incomplete);
    }
    let video = named.and_then(|id| found.iter().find(|video| video.id == id).cloned());
    Ok(Answer { text, video })
}

fn failure(error: CallError) -> Failure {
    match error {
        CallError::Api(error) => match error.kind() {
            ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied => Failure::BadKey,
            ApiErrorKind::RateLimit | ApiErrorKind::Overloaded => Failure::Busy,
            _ => Failure::Other(error.to_string()),
        },
        CallError::Timeout(_) | CallError::Connection(_) => Failure::Offline,
        error => Failure::Other(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anthropic::transport::mock::MockHttpClient;
    use serde_json::{Value, json};

    const URL: &str = "https://www.youtube.com/watch?v=abcdefghijk";

    fn reply(stop: &str, content: Value) -> Value {
        json!({"id": "msg_1", "type": "message", "role": "assistant", "model": MODEL, "content": content, "stop_reason": stop,
            "stop_sequence": null, "usage": {"input_tokens": 1, "output_tokens": 1}})
    }

    fn search(url: &str) -> Value {
        json!({"type": "web_search_tool_result", "tool_use_id": "srv_1", "content": [
            {"type": "web_search_result", "url": url, "title": "J cut", "encrypted_content": "x", "page_age": null}]})
    }

    fn asked(api: &MockHttpClient) -> Result<Answer, Failure> {
        let question = Question { text: "Hoe knip ik?".into(), language: "Nederlands".into(), ..Question::default() };
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(answer(&api.client(), &question))
    }

    /// A video shows only when a search returned it, over a paused turn too; one the model made up is dropped.
    #[test]
    fn only_a_video_the_search_returned_is_shown() {
        for (returned, shown) in [(URL, true), ("https://www.youtube.com/watch?v=zzzzzzzzzzz", false)] {
            let api = MockHttpClient::new();
            api.push_json(200, reply("pause_turn", json!([search(returned)])));
            api.push_json(200, reply("end_turn", json!([{"type": "text", "text": format!("1. Kies het mes.\nVIDEO: {URL}")}])));
            let answer = asked(&api).unwrap();
            assert_eq!(answer.text, "1. Kies het mes.");
            assert_eq!(answer.video.map(|v| v.url()), shown.then(|| URL.to_string()));
            let resumed = api.last_request().json();
            assert_eq!(resumed["messages"].as_array().map(Vec::len), Some(2), "the paused turn is sent back");
        }
    }

    #[test]
    fn a_refusal_a_cut_off_answer_and_a_bad_key_are_told_apart() {
        for (stop, want) in [("refusal", Failure::Declined), ("max_tokens", Failure::Incomplete)] {
            let api = MockHttpClient::new();
            api.push_json(200, reply(stop, json!([{"type": "text", "text": "1. half"}])));
            assert_eq!(asked(&api), Err(want));
        }
        let api = MockHttpClient::new();
        api.push_json(401, json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}));
        assert_eq!(asked(&api), Err(Failure::BadKey));
    }
}
