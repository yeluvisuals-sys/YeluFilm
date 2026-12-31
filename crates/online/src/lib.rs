//! What YeluFilm does on the internet, each time only because the person pressed a button for it:
//!
//! - [`openverse`]: finding music and sounds that others made free to use, and downloading one of them;
//! - [`youtube`]: signing in to YouTube with the person's own Google registration and uploading a film.
//!
//! Every call blocks, so the interface runs it on a thread of its own ([`run`]). Nothing here is a project change.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

pub mod openverse;
pub mod youtube;

#[cfg(test)]
mod test_server;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// Why something online did not work. The interface words each one in its language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No connection, or no answer in time.
    Offline,
    /// The person stopped it.
    Cancelled,
    /// The service asks to wait: too many requests, or today's share is used up.
    Busy,
    /// The file on this computer could not be read or written.
    File(String),
    /// YouTube does not know the sign-in any more.
    SignedOut,
    /// The person did not give permission on Google's page.
    Refused,
    /// The chosen file is not the registration of a desktop app.
    WrongRegistration,
    /// The YouTube service is not turned on in the registration.
    ServiceOff,
    /// The Google account has no YouTube channel.
    NoChannel,
    /// Anything else, as the service words it.
    Other(String),
}

/// How far a job is, and the wish to stop it; shared between the interface and the thread that works.
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}

impl Progress {
    /// From 0 to 1.
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 { 0.0 } else { (self.done.load(Ordering::Relaxed) as f64 / total as f64) as f32 }
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    fn check(&self) -> Result<(), Failure> {
        if self.cancel.load(Ordering::Relaxed) { Err(Failure::Cancelled) } else { Ok(()) }
    }
}

/// Runs `job` on a thread of its own. Its answer arrives on the receiver, and `wake` runs after it was sent.
pub fn run<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, Failure> + Send + 'static,
    wake: impl FnOnce() + Send + 'static,
) -> Receiver<Result<T, Failure>> {
    let (tx, rx) = channel();
    let thread_tx = tx.clone();
    let spawned = std::thread::Builder::new().name("yelufilm-online".into()).spawn(move || {
        let _ = thread_tx.send(job());
        wake();
    });
    if let Err(error) = spawned {
        let _ = tx.send(Err(Failure::Other(error.to_string())));
    }
    rx
}

/// The web client. It gives every status back as an answer. It follows `redirects` of them: YouTube's upload uses
/// status 308 for "go on", which is no redirect there.
fn agent(redirects: u32) -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .http_status_as_error(false)
        .max_redirects(redirects)
        .max_redirects_will_error(false)
        .user_agent(concat!("YeluFilm/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(90)))
        .build()
        .into()
}

fn offline(_: ureq::Error) -> Failure {
    Failure::Offline
}

/// The body as text, at most 4 MB of it.
fn text(response: &mut ureq::http::Response<ureq::Body>) -> Result<String, Failure> {
    response.body_mut().with_config().limit(4 << 20).read_to_string().map_err(offline)
}
