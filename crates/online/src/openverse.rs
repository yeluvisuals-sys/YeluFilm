//! Music and sounds that others made free to use, found through Openverse (<https://openverse.org>), which searches
//! Freesound, Jamendo, Wikimedia Commons and others. Only works that may be used in a film that earns money are asked
//! for: public domain (CC0, PDM), or free with the maker's name (CC BY).

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};

use crate::{Failure, Progress, agent, offline, text};

const SEARCH: &str = "https://api.openverse.org/v1/audio/";
/// The most results an app without an account gets at once.
const PAGE: &str = "20";
/// The longest search, as Openverse sets it.
const MAX_QUERY: usize = 200;
/// The largest file that is downloaded.
const MAX_BYTES: u64 = 300 << 20;
/// The file types YeluFilm opens.
const TYPES: [&str; 4] = ["mp3", "wav", "flac", "ogg"];

/// What to look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Music,
    Effect,
}

/// One found sound.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub creator: String,
    /// `cc0`, `pdm` or `by`.
    pub license: String,
    pub license_url: String,
    /// The page of the work, where its licence can be checked.
    pub page: String,
    pub seconds: f64,
    /// The line that names the maker, for the licences that ask for it.
    pub credit: Option<String>,
    url: String,
    extension: String,
}

#[derive(Deserialize)]
struct Found {
    #[serde(default)]
    results: Vec<Entry>,
}

/// A result as Openverse describes it; every field but the address may be missing.
#[derive(Deserialize)]
struct Entry {
    id: String,
    url: Option<String>,
    title: Option<String>,
    creator: Option<String>,
    license: Option<String>,
    license_url: Option<String>,
    foreign_landing_url: Option<String>,
    attribution: Option<String>,
    filetype: Option<String>,
    /// Milliseconds.
    duration: Option<f64>,
}

impl Entry {
    fn track(self) -> Option<Track> {
        let license = self.license?.to_lowercase();
        // asked for, and checked again: another licence never gets into a film
        if !["cc0", "pdm", "by"].contains(&license.as_str()) {
            return None;
        }
        let url = self.url.filter(|url| url.starts_with("https://"))?;
        let named = |name: &str| TYPES.iter().find(|t| name.eq_ignore_ascii_case(t)).map(|t| (*t).to_string());
        let in_address = || url::Url::parse(&url).ok().and_then(|u| Path::new(u.path()).extension().and_then(|e| named(&e.to_string_lossy())));
        let extension = self.filetype.as_deref().and_then(named).or_else(in_address).unwrap_or_else(|| "mp3".into());
        let title = self.title.unwrap_or_default().trim().to_string();
        let creator = self.creator.unwrap_or_default().trim().to_string();
        let page = self.foreign_landing_url.filter(|page| page.starts_with("http")).unwrap_or_default();
        let license_url = self.license_url.unwrap_or_default();
        let credit = (license == "by").then(|| {
            self.attribution.filter(|line| !line.trim().is_empty()).unwrap_or_else(|| format!("\"{title}\" by {creator}, CC BY, {license_url}, {page}"))
        });
        let title = if title.is_empty() { creator.clone() } else { title };
        Some(Track { id: self.id, title, creator, license, license_url, page, seconds: self.duration.unwrap_or(0.0) / 1000.0, credit, url, extension })
    }
}

/// Finds sounds by words, in any language the makers used (mostly English).
pub fn search(query: &str, kind: Kind) -> Result<Vec<Track>, Failure> {
    search_at(SEARCH, query, kind)
}

fn search_at(address: &str, query: &str, kind: Kind) -> Result<Vec<Track>, Failure> {
    let query: String = query.trim().chars().take(MAX_QUERY).collect();
    let mut response = agent(5)
        .get(address)
        .query("q", &query)
        .query("license", "cc0,pdm,by")
        .query("category", if kind == Kind::Music { "music" } else { "sound_effect" })
        .query("page_size", PAGE)
        .call()
        .map_err(offline)?;
    let status = response.status().as_u16();
    let body = text(&mut response)?;
    match status {
        200 => {
            let found: Found = serde_json::from_str(&body).map_err(|e| Failure::Other(e.to_string()))?;
            Ok(found.results.into_iter().filter_map(Entry::track).collect())
        }
        429 => Err(Failure::Busy),
        500.. => Err(Failure::Offline),
        _ => Err(Failure::Other(format!("Openverse: {status}"))),
    }
}

/// `name` as a file name every system takes.
fn file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(80).collect();
    let clean = clean.trim().trim_matches('.').trim();
    if clean.is_empty() { "Sound".into() } else { clean.to_string() }
}

/// Downloads `track` into `dir` and gives its file. A sound that is there already is not downloaded again.
pub fn download(track: &Track, dir: &Path, progress: &Progress) -> Result<PathBuf, Failure> {
    let file_error = |e: std::io::Error| Failure::File(e.to_string());
    let id: String = track.id.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    let path = dir.join(format!("{} {id}.{}", file_name(&track.title), track.extension));
    if path.is_file() {
        return Ok(path);
    }
    let mut response = agent(5).get(&track.url).call().map_err(offline)?;
    match response.status().as_u16() {
        200 => {}
        429 => return Err(Failure::Busy),
        status => return Err(Failure::Other(format!("{status}: {}", track.page))),
    }
    let total = response.body().content_length().unwrap_or(0);
    progress.total.store(total, Ordering::Relaxed);
    std::fs::create_dir_all(dir).map_err(file_error)?;
    let part = path.with_extension("part");
    let result = (|| {
        let mut file = std::fs::File::create(&part).map_err(file_error)?;
        let mut body = response.body_mut().with_config().limit(MAX_BYTES).reader();
        let mut buffer = vec![0u8; 64 << 10];
        let mut got = 0u64;
        loop {
            progress.check()?;
            let n = body.read(&mut buffer).map_err(|_| Failure::Offline)?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n]).map_err(file_error)?;
            got += n as u64;
            progress.done.store(got, Ordering::Relaxed);
        }
        if got == 0 || (total > 0 && got < total) {
            return Err(Failure::Offline);
        }
        Ok(())
    })();
    match result {
        Ok(()) => std::fs::rename(&part, &path).map_err(file_error).map(|()| path),
        Err(error) => {
            let _ = std::fs::remove_file(&part);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::Server;

    /// Only the free licences come through, a work that wants its maker named says how, and one with no sound is left out.
    #[test]
    fn only_sounds_that_may_be_used_are_found() {
        let entry = |id: &str, license: &str, url: &str| {
            format!(
                r#"{{"id":"{id}","title":"Song {id}","creator":"Ann","license":"{license}","license_version":"4.0","license_url":"https://cc/{license}",
                "url":"{url}","foreign_landing_url":"https://example.org/{id}","duration":61500,"filetype":null,"attribution":"Song {id} by Ann","genres":null}}"#
            )
        };
        let results = [
            entry("a", "cc0", "https://x.org/a.ogg"),
            entry("b", "by", "https://x.org/b"),
            entry("c", "by-nc", "https://x.org/c.mp3"),
            entry("d", "by", "file:///etc"),
        ];
        let server = Server::start(vec![(200, vec![], format!(r#"{{"result_count":4,"results":[{}]}}"#, results.join(",")))]);
        let found = search_at(&server.address("/v1/audio/"), "zachte piano", Kind::Music).unwrap();
        assert_eq!(found.iter().map(|t| (t.id.as_str(), t.extension.as_str())).collect::<Vec<_>>(), [("a", "ogg"), ("b", "mp3")]);
        assert_eq!(found[0].credit, None);
        assert_eq!(found[1].credit.as_deref(), Some("Song b by Ann"));
        assert_eq!(found[0].seconds, 61.5);
        let asked = server.requests().remove(0);
        assert!(asked.head.contains("category=music") && asked.head.contains("license=cc0"), "{}", asked.head);
    }

    #[test]
    fn a_download_is_whole_or_not_there() {
        let dir = tempfile::tempdir().unwrap();
        let server = Server::start(vec![(200, vec![], "sound".into()), (404, vec![], String::new())]);
        let track = |id: &str| Track { id: id.into(), title: "A/B: rain?".into(), url: server.address("/x"), extension: "mp3".into(), ..Track::default() };
        let path = download(&track("one"), dir.path(), &Progress::default()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"sound");
        assert_eq!(path.parent(), Some(dir.path()));
        assert!(download(&track("two"), dir.path(), &Progress::default()).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
