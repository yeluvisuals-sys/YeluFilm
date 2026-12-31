//! Uploading a film to the person's own YouTube channel.
//!
//! Google wants every app that uploads to be registered. YeluFilm ships no registration: the person makes one in the
//! Google Cloud console, once, and gives YeluFilm the file Google hands out ([`Registration`]). Signing in happens in
//! the web browser on Google's own page, so YeluFilm never sees a password; Google sends the browser back to an address
//! on this computer with a code (OAuth 2.0 for desktop apps, with PKCE). The only permission asked is uploading.
//!
//! The upload goes in parts, so a lost connection costs one part and not the whole film.

use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest as _;

use crate::{Failure, Progress, agent, offline, text};

/// Uploading, and nothing else on the account.
const SCOPE: &str = "https://www.googleapis.com/auth/youtube.upload";
/// How long the sign-in page may stay open.
const PATIENCE: Duration = Duration::from_secs(300);
/// One part of an upload; YouTube wants a multiple of 256 KB.
const PART: usize = 8 << 20;
/// How often one part is tried before the upload gives up.
const TRIES: u32 = 6;
const FILE: &str = "youtube.json";

pub const MAX_TITLE: usize = 100;
/// YouTube counts the description in bytes.
pub const MAX_DESCRIPTION: usize = 5000;
pub const MAX_TAGS: usize = 500;

/// YouTube's own upload page, for a film that is uploaded by hand.
pub const UPLOAD_PAGE: &str = "https://www.youtube.com/upload";
/// Where the person makes the registration.
pub const CONSOLE: &str = "https://console.cloud.google.com/auth/clients";
pub const TERMS: &str = "https://www.youtube.com/t/terms";
pub const GOOGLE_PRIVACY: &str = "https://policies.google.com/privacy";
/// Where a Google account lists, and takes back, what apps may do.
pub const PERMISSIONS: &str = "https://myaccount.google.com/permissions";

/// The addresses of Google's services.
#[derive(Clone, Debug)]
struct Service {
    sign_in: String,
    token: String,
    revoke: String,
    upload: String,
    part: usize,
    /// The wait after a first failed try; it doubles with each next one.
    pause: Duration,
}

impl Default for Service {
    fn default() -> Self {
        Self {
            sign_in: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            upload: "https://www.googleapis.com/upload/youtube/v3/videos".into(),
            part: PART,
            pause: Duration::from_secs(1),
        }
    }
}

/// The person's own registration at Google.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registration {
    client_id: String,
    client_secret: String,
}

impl Registration {
    /// Reads the file Google gives for a desktop app (`client_secret_….json`).
    pub fn from_file(path: &Path) -> Result<Self, Failure> {
        let size = std::fs::metadata(path).map_err(|e| Failure::File(e.to_string()))?.len();
        if size > 64 << 10 {
            return Err(Failure::WrongRegistration);
        }
        let text = std::fs::read_to_string(path).map_err(|e| Failure::File(e.to_string()))?;
        let file: Value = serde_json::from_str(&text).map_err(|_| Failure::WrongRegistration)?;
        // a registration for a website sits under "web" and cannot sign in from a computer
        serde_json::from_value(file["installed"].clone()).map_err(|_| Failure::WrongRegistration)
    }
}

/// The registration and the sign-in, kept in one file in YeluFilm's data folder that only this user can read. Neither
/// is ever logged or part of a project.
#[derive(Clone, Default)]
pub struct Account {
    path: Option<PathBuf>,
    pub registration: Option<Registration>,
    /// What Google gave to upload with until the person takes it back.
    refresh_token: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    registration: Option<Registration>,
    refresh_token: Option<String>,
}

impl Account {
    /// The account saved in the data folder `dir`; `None` keeps nothing after the session.
    pub fn load(dir: Option<&Path>) -> Self {
        let path = dir.map(|dir| dir.join(FILE));
        let saved: Saved = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Self { path, registration: saved.registration, refresh_token: saved.refresh_token }
    }

    pub fn signed_in(&self) -> bool {
        self.registration.is_some() && self.refresh_token.is_some()
    }

    pub fn register(&mut self, registration: Registration) -> Result<(), Failure> {
        self.registration = Some(registration);
        self.refresh_token = None;
        self.save()
    }

    pub fn sign_in(&mut self, session: SignedIn) -> Result<(), Failure> {
        self.refresh_token = Some(session.0);
        self.save()
    }

    /// Forgets the sign-in on this computer and gives it back, for [`revoke`].
    pub fn sign_out(&mut self) -> Result<Option<SignedIn>, Failure> {
        let had = self.refresh_token.take().map(SignedIn);
        self.save().map(|()| had)
    }

    /// Forgets everything, the registration too.
    pub fn forget(&mut self) -> Result<Option<SignedIn>, Failure> {
        self.registration = None;
        self.sign_out()
    }

    fn save(&self) -> Result<(), Failure> {
        let Some(path) = &self.path else { return Ok(()) };
        let error = |e: std::io::Error| Failure::File(e.to_string());
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(error(e)),
            _ => {}
        }
        if self.registration.is_none() {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(error)?;
        }
        let saved = Saved { registration: self.registration.clone(), refresh_token: self.refresh_token.clone() };
        let text = serde_json::to_string(&saved).map_err(|e| Failure::File(e.to_string()))?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path).and_then(|mut file| file.write_all(text.as_bytes())).map_err(error)
    }
}

/// A sign-in at Google.
pub struct SignedIn(String);

/// What the browser shows once Google sent it back.
#[derive(Clone, Debug, Default)]
pub struct Words {
    pub done: String,
    pub refused: String,
}

fn random() -> Result<String, Failure> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| Failure::Other(e.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Signs in: `open` gets the address of Google's page for the web browser, then this waits until the person gave
/// permission there.
pub fn sign_in(registration: &Registration, words: &Words, progress: &Progress, open: impl FnOnce(String)) -> Result<SignedIn, Failure> {
    sign_in_at(&Service::default(), registration, words, progress, open)
}

fn sign_in_at(service: &Service, registration: &Registration, words: &Words, progress: &Progress, open: impl FnOnce(String)) -> Result<SignedIn, Failure> {
    let other = |e: std::io::Error| Failure::Other(e.to_string());
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(other)?;
    listener.set_nonblocking(true).map_err(other)?;
    let back = format!("http://127.0.0.1:{}", listener.local_addr().map_err(other)?.port());
    let (state, verifier) = (random()?, random()?);
    let challenge = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
    let page = url::Url::parse_with_params(
        &service.sign_in,
        [
            ("client_id", registration.client_id.as_str()),
            ("redirect_uri", &back),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            // a sign-in that lasts, also when the person gave permission before
            ("access_type", "offline"),
            ("prompt", "consent"),
        ],
    )
    .map_err(|e| Failure::Other(e.to_string()))?;
    open(page.into());
    let code = wait_for_code(&listener, &state, words, progress)?;
    let answer = token(
        service,
        &[
            ("client_id", &registration.client_id),
            ("client_secret", &registration.client_secret),
            ("code", &code),
            ("code_verifier", &verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", &back),
        ],
    )?;
    answer["refresh_token"].as_str().map(|t| SignedIn(t.to_string())).ok_or(Failure::Refused)
}

/// Waits until the browser comes back with the code that belongs to `state`.
fn wait_for_code(listener: &TcpListener, state: &str, words: &Words, progress: &Progress) -> Result<String, Failure> {
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        progress.check()?;
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(answer) = read_answer(stream, state, words) {
                    return answer;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    Err(Failure::Refused)
}

/// One request to the address on this computer. `None` for one that is not Google's answer (the browser also asks for
/// an icon, and any program can knock here).
fn read_answer(mut stream: TcpStream, state: &str, words: &Words) -> Option<Result<String, Failure>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut request = Vec::new();
    let mut buffer = [0u8; 2048];
    while !request.windows(2).any(|pair| pair == b"\r\n") && request.len() < 16 << 10 {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => request.extend_from_slice(&buffer[..n]),
        }
    }
    let line = String::from_utf8_lossy(&request);
    let target = line.lines().next()?.strip_prefix("GET ")?.split(' ').next()?.to_string();
    let url = url::Url::parse("http://127.0.0.1").ok()?.join(&target).ok()?;
    let value = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
    let ours = value("state").as_deref() == Some(state);
    let code = value("code").filter(|_| ours);
    let refused = ours && value("error").is_some();
    let (status, message) = match (&code, refused) {
        (Some(_), _) => ("200 OK", words.done.as_str()),
        (None, true) => ("200 OK", words.refused.as_str()),
        (None, false) => ("404 Not Found", ""),
    };
    let message = message.replace('&', "&amp;").replace('<', "&lt;");
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>YeluFilm</title><body style=\"font:20px system-ui;background:#1b1d20;color:#e8e6e1;\
         display:grid;place-items:center;height:90vh;text-align:center\"><p>{message}</p>"
    );
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    match code {
        Some(code) => Some(Ok(code)),
        None => refused.then_some(Err(Failure::Refused)),
    }
}

fn token(service: &Service, form: &[(&str, &str)]) -> Result<Value, Failure> {
    let mut response = agent(0).post(&service.token).send_form(form.iter().copied()).map_err(offline)?;
    let status = response.status().as_u16();
    let answer: Value = serde_json::from_str(&text(&mut response)?).unwrap_or_default();
    match (status, answer["error"].as_str()) {
        (200, _) => Ok(answer),
        // taken back, or older than Google keeps it
        (_, Some("invalid_grant")) => Err(Failure::SignedOut),
        (_, Some("invalid_client" | "unauthorized_client" | "deleted_client")) => Err(Failure::WrongRegistration),
        (500.., _) => Err(Failure::Offline),
        (_, error) => Err(Failure::Other(format!("Google: {status} {}", answer["error_description"].as_str().or(error).unwrap_or_default()))),
    }
}

/// Tells Google that YeluFilm may no longer upload.
pub fn revoke(session: SignedIn) -> Result<(), Failure> {
    let service = Service::default();
    let response = agent(0).post(&service.revoke).send_form([("token", session.0.as_str())]).map_err(offline)?;
    // 400: Google had already forgotten it
    if matches!(response.status().as_u16(), 200 | 400) { Ok(()) } else { Err(Failure::Offline) }
}

/// Who may watch the video.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    /// Only the person, until they change it on YouTube.
    #[default]
    Private,
    /// Everyone who has the link.
    Unlisted,
    Public,
}

/// What goes with the video.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub audience: Audience,
    pub made_for_kids: bool,
}

impl Details {
    /// The details as YouTube takes them: it refuses `<` and `>`, and texts that are too long.
    fn body(&self) -> Value {
        let clean = |text: &str| text.trim().replace('<', "‹").replace('>', "›");
        let title: String = clean(&self.title).chars().take(MAX_TITLE).collect();
        let mut description = clean(&self.description);
        while description.len() > MAX_DESCRIPTION {
            description.pop();
        }
        let mut length = 0;
        let tags: Vec<String> = self
            .tags
            .iter()
            .map(|tag| clean(tag))
            .filter(|tag| !tag.is_empty())
            .take_while(|tag| {
                // YouTube puts quotes around a tag of several words, and a comma between two
                length += tag.chars().count() + 3;
                length <= MAX_TAGS
            })
            .collect();
        json!({
            "snippet": {"title": title, "description": description, "tags": tags},
            "status": {"privacyStatus": self.audience, "selfDeclaredMadeForKids": self.made_for_kids},
        })
    }
}

/// A video that is on YouTube.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uploaded {
    pub id: String,
    pub channel: String,
    /// Who may watch it according to YouTube, which can differ from what was asked.
    pub audience: Option<Audience>,
}

impl Uploaded {
    pub fn url(&self) -> String {
        format!("https://youtu.be/{}", self.id)
    }

    fn read(answer: &str) -> Result<Self, Failure> {
        let answer: Value = serde_json::from_str(answer).unwrap_or_default();
        let id = answer["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| Failure::Other("YouTube: no video".into()))?;
        Ok(Self {
            id: id.to_string(),
            channel: answer["snippet"]["channelTitle"].as_str().unwrap_or_default().to_string(),
            audience: serde_json::from_value(answer["status"]["privacyStatus"].clone()).ok(),
        })
    }
}

/// Uploads the film `file`. `progress` counts its bytes.
pub fn upload(account: &Account, file: &Path, details: &Details, progress: &Progress) -> Result<Uploaded, Failure> {
    Upload::start(Service::default(), account, file, details, progress)?.finish()
}

struct Upload<'a> {
    service: Service,
    agent: ureq::Agent,
    account: &'a Account,
    access: String,
    file: std::fs::File,
    total: u64,
    kind: &'static str,
    /// The address of this one upload.
    session: String,
    progress: &'a Progress,
}

/// How YouTube took a part.
enum Step {
    Done(Uploaded),
    /// It has everything before this byte.
    Next(u64),
    SignIn,
    Again,
}

impl<'a> Upload<'a> {
    fn start(service: Service, account: &'a Account, path: &Path, details: &Details, progress: &'a Progress) -> Result<Self, Failure> {
        let file = std::fs::File::open(path).map_err(|e| Failure::File(e.to_string()))?;
        let total = file.metadata().map_err(|e| Failure::File(e.to_string()))?.len();
        if total == 0 {
            return Err(Failure::File(path.display().to_string()));
        }
        progress.total.store(total, Ordering::Relaxed);
        let kind = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("mp4" | "m4v") => "video/mp4",
            Some("mov") => "video/quicktime",
            Some("webm") => "video/webm",
            Some("mkv") => "video/x-matroska",
            _ => "application/octet-stream",
        };
        let access = access(&service, account)?;
        let agent = agent(0);
        let mut response = agent
            .post(&service.upload)
            .query("uploadType", "resumable")
            .query("part", "snippet,status")
            .header("Authorization", format!("Bearer {access}"))
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Length", total.to_string())
            .header("X-Upload-Content-Type", kind)
            .send(details.body().to_string())
            .map_err(offline)?;
        let session = response.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_string);
        match (response.status().as_u16(), session) {
            (200, Some(session)) => Ok(Self { service, agent, account, access, file, total, kind, session, progress }),
            (status, _) => Err(refusal(status, &text(&mut response)?)),
        }
    }

    fn finish(mut self) -> Result<Uploaded, Failure> {
        let mut buffer = vec![0u8; self.service.part];
        let (mut at, mut failed) = (0u64, 0u32);
        // where YouTube is has to be asked after a part that went wrong
        let mut ask = false;
        loop {
            self.progress.check()?;
            let step = if ask { self.send(&[], format!("bytes */{}", self.total))? } else { self.part(at, &mut buffer)? };
            match step {
                Step::Done(video) => {
                    self.progress.done.store(self.total, Ordering::Relaxed);
                    return Ok(video);
                }
                Step::Next(next) => {
                    if next > at {
                        failed = 0;
                    } else if !ask {
                        failed += 1;
                    }
                    at = next.min(self.total);
                    ask = false;
                    self.progress.done.store(at, Ordering::Relaxed);
                }
                Step::SignIn => {
                    self.access = access(&self.service, self.account)?;
                    failed += 1;
                    ask = true;
                }
                Step::Again => {
                    failed += 1;
                    ask = true;
                    self.wait(failed)?;
                }
            }
            if failed >= TRIES {
                return Err(Failure::Offline);
            }
        }
    }

    /// Waits longer after each failed try, but never past a wish to stop.
    fn wait(&self, failed: u32) -> Result<(), Failure> {
        let until = Instant::now() + self.service.pause * 2u32.saturating_pow(failed.min(6) - 1);
        while Instant::now() < until {
            self.progress.check()?;
            std::thread::sleep(Duration::from_millis(50).min(self.service.pause));
        }
        Ok(())
    }

    fn part(&mut self, at: u64, buffer: &mut [u8]) -> Result<Step, Failure> {
        let error = |e: std::io::Error| Failure::File(e.to_string());
        if at >= self.total {
            return self.send(&[], format!("bytes */{}", self.total));
        }
        let length = (self.total - at).min(buffer.len() as u64) as usize;
        self.file.seek(SeekFrom::Start(at)).map_err(error)?;
        self.file.read_exact(&mut buffer[..length]).map_err(error)?;
        self.send(&buffer[..length], format!("bytes {at}-{}/{}", at + length as u64 - 1, self.total))
    }

    fn send(&self, bytes: &[u8], range: String) -> Result<Step, Failure> {
        let sent = self
            .agent
            .put(&self.session)
            .header("Authorization", format!("Bearer {}", self.access))
            .header("Content-Type", self.kind)
            .header("Content-Range", range)
            .send(bytes);
        let Ok(mut response) = sent else { return Ok(Step::Again) };
        match response.status().as_u16() {
            200 | 201 => Uploaded::read(&text(&mut response)?).map(Step::Done),
            308 => {
                // "bytes=0-524287": the last byte it has. Without it, it has none.
                let last = response.headers().get("range").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit('-').next()?.parse::<u64>().ok());
                Ok(Step::Next(last.map_or(0, |last| last.saturating_add(1))))
            }
            401 => Ok(Step::SignIn),
            408 | 429 | 500.. => Ok(Step::Again),
            status => Err(refusal(status, &text(&mut response)?)),
        }
    }
}

/// A key to upload with for the next hour.
fn access(service: &Service, account: &Account) -> Result<String, Failure> {
    let (Some(registration), Some(refresh)) = (&account.registration, &account.refresh_token) else { return Err(Failure::SignedOut) };
    let answer = token(
        service,
        &[
            ("client_id", &registration.client_id),
            ("client_secret", &registration.client_secret),
            ("refresh_token", refresh),
            ("grant_type", "refresh_token"),
        ],
    )?;
    answer["access_token"].as_str().map(str::to_string).ok_or(Failure::SignedOut)
}

/// Why YouTube refused.
fn refusal(status: u16, body: &str) -> Failure {
    let answer: Value = serde_json::from_str(body).unwrap_or_default();
    let error = &answer["error"];
    let reason = error["errors"][0]["reason"].as_str().unwrap_or_default();
    match (status, reason) {
        (401, "youtubeSignupRequired") => Failure::NoChannel,
        (401, _) => Failure::SignedOut,
        (_, "accessNotConfigured" | "SERVICE_DISABLED") => Failure::ServiceOff,
        (429, _) | (_, "quotaExceeded" | "uploadLimitExceeded" | "rateLimitExceeded" | "dailyLimitExceeded") => Failure::Busy,
        (500.., _) => Failure::Offline,
        _ => Failure::Other(format!("YouTube: {}", error["message"].as_str().filter(|m| !m.is_empty()).unwrap_or(&status.to_string()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::Server;

    fn registration() -> Registration {
        Registration { client_id: "id".into(), client_secret: "secret".into() }
    }

    fn service(server: &Server, part: usize) -> Service {
        Service {
            sign_in: server.address("/auth"),
            token: server.address("/token"),
            revoke: String::new(),
            upload: server.address("/upload"),
            part,
            pause: Duration::from_millis(1),
        }
    }

    fn token_reply() -> crate::test_server::Reply {
        (200, vec![], r#"{"access_token":"key","expires_in":3599}"#.into())
    }

    fn video() -> String {
        r#"{"id":"abcdefghijk","snippet":{"channelTitle":"Yelu"},"status":{"privacyStatus":"private"}}"#.into()
    }

    fn try_upload(server: &Server, film: &[u8]) -> Result<Uploaded, Failure> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("film.mp4");
        std::fs::write(&path, film).unwrap();
        let account = Account { path: None, registration: Some(registration()), refresh_token: Some("refresh".into()) };
        let details = Details { title: "Mijn <film>".into(), ..Details::default() };
        Upload::start(service(server, 4), &account, &path, &details, &Progress::default())?.finish()
    }

    /// The film arrives in parts; after a failed part it goes on from the byte YouTube says it has.
    #[test]
    fn an_upload_goes_on_where_it_broke_off() {
        let server = Server::start(vec![
            token_reply(),
            (200, vec![("Location", "{address}/session".into())], String::new()),
            (308, vec![("Range", "bytes=0-3".into())], String::new()),
            (503, vec![], String::new()),
            (308, vec![("Range", "bytes=0-5".into())], String::new()),
            (201, vec![], video()),
        ]);
        let uploaded = try_upload(&server, b"0123456789").unwrap();
        assert_eq!((uploaded.url().as_str(), uploaded.channel.as_str(), uploaded.audience), ("https://youtu.be/abcdefghijk", "Yelu", Some(Audience::Private)));
        let requests = server.requests();
        let details: Value = serde_json::from_slice(&requests[1].body).unwrap();
        assert_eq!(details["status"]["privacyStatus"], "private");
        assert_eq!(details["snippet"]["title"], "Mijn ‹film›");
        let parts: Vec<(&[u8], bool)> = requests[2..].iter().zip(["0-3/10", "4-7/10", "*/10", "6-9/10"]).map(|(r, range)| (&r.body[..], r.head.contains(range))).collect();
        assert_eq!(parts, [(&b"0123"[..], true), (b"4567", true), (b"", true), (b"6789", true)]);
    }

    #[test]
    fn what_youtube_refuses_is_told_apart() {
        for (status, reason, want) in [
            (401, "youtubeSignupRequired", Failure::NoChannel),
            (403, "accessNotConfigured", Failure::ServiceOff),
            (403, "quotaExceeded", Failure::Busy),
        ] {
            let server = Server::start(vec![token_reply(), (status, vec![], format!(r#"{{"error":{{"message":"no","errors":[{{"reason":"{reason}"}}]}}}}"#))]);
            assert_eq!(try_upload(&server, b"film"), Err(want));
        }
        let server = Server::start(vec![(400, vec![], r#"{"error":"invalid_grant"}"#.into())]);
        assert_eq!(try_upload(&server, b"film"), Err(Failure::SignedOut));
    }

    /// The browser comes back with a code, after a visit that is not Google's; the code is traded with the secret that
    /// belongs to the challenge on the page.
    #[test]
    fn signing_in_takes_only_the_answer_that_belongs_to_it() {
        let server = Server::start(vec![(200, vec![], r#"{"access_token":"a","refresh_token":"keep"}"#.into())]);
        let page = std::sync::Mutex::new(String::new());
        let words = Words { done: "Klaar".into(), refused: "Nee".into() };
        let session = sign_in_at(&service(&server, 4), &registration(), &words, &Progress::default(), |address| {
            *page.lock().unwrap() = address.clone();
            std::thread::spawn(move || {
                let url = url::Url::parse(&address).unwrap();
                let value = |name: &str| url.query_pairs().find(|(k, _)| k == name).unwrap().1.into_owned();
                for query in ["code=evil&state=wrong".to_string(), format!("code=good&state={}", value("state"))] {
                    let mut stream = TcpStream::connect(value("redirect_uri").trim_start_matches("http://")).unwrap();
                    write!(stream, "GET /?{query} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
                    let mut answer = String::new();
                    let _ = stream.read_to_string(&mut answer);
                }
            });
        })
        .unwrap();
        assert_eq!(session.0, "keep");
        let form: std::collections::HashMap<String, String> = url::form_urlencoded::parse(&server.requests()[0].body).into_owned().collect();
        assert_eq!(form["code"], "good");
        let challenge = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(form["code_verifier"].as_bytes()));
        assert!(page.lock().unwrap().contains(&challenge));
    }

    #[test]
    fn an_account_is_kept_for_this_user_alone_until_it_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("client_secret.json");
        std::fs::write(&file, r#"{"web":{"client_id":"id","client_secret":"secret"}}"#).unwrap();
        assert!(matches!(Registration::from_file(&file), Err(Failure::WrongRegistration)));
        std::fs::write(&file, r#"{"installed":{"client_id":"id","project_id":"p","client_secret":"secret"}}"#).unwrap();
        let mut account = Account::load(Some(dir.path()));
        account.register(Registration::from_file(&file).ok().unwrap()).unwrap();
        account.sign_in(SignedIn("keep".into())).unwrap();
        assert!(Account::load(Some(dir.path())).signed_in());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(dir.path().join(FILE)).unwrap().permissions().mode() & 0o077, 0);
        }
        account.sign_out().unwrap();
        let again = Account::load(Some(dir.path()));
        assert!(again.registration.is_some() && !again.signed_in());
        account.forget().unwrap();
        assert!(!dir.path().join(FILE).exists());
    }
}
