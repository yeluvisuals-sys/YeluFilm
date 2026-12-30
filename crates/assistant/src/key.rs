//! Where the person's own API key is kept: one file in YeluFilm's data folder that only they can read, or the
//! `ANTHROPIC_API_KEY` environment variable. The key is never logged and never part of a project or the preferences.

use std::io::Write as _;
use std::path::{Path, PathBuf};

const FILE: &str = "assistant.key";

/// The saved API key.
#[derive(Clone, Debug)]
pub struct KeyStore {
    path: Option<PathBuf>,
}

impl KeyStore {
    /// The store in the data folder `dir`; `None` keeps no key (a session without a data folder).
    pub fn new(dir: Option<&Path>) -> Self {
        Self { path: dir.map(|dir| dir.join(FILE)) }
    }

    /// The saved key, else the environment's.
    pub fn load(&self) -> Option<String> {
        let clean = |key: String| Some(key.trim().to_string()).filter(|key| !key.is_empty());
        let path = self.path.as_ref()?;
        std::fs::read_to_string(path).ok().and_then(clean).or_else(|| std::env::var("ANTHROPIC_API_KEY").ok().and_then(clean))
    }

    /// Saves `key`, readable by this user alone.
    pub fn save(&self, key: &str) -> std::io::Result<()> {
        let path = self.path.as_ref().ok_or_else(|| std::io::Error::from(std::io::ErrorKind::Unsupported))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // A new file each time, so the mode holds for a file that existed with a wider one.
        self.remove()?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path)?.write_all(key.trim().as_bytes())
    }

    /// Forgets the saved key.
    pub fn remove(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_key_reads_back_for_this_user_alone_until_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = KeyStore::new(Some(dir.path()));
        store.save(" sk-test \n").unwrap();
        assert_eq!(store.load().as_deref(), Some("sk-test"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(dir.path().join(FILE)).unwrap().permissions().mode() & 0o077, 0);
        }
        store.remove().unwrap();
        assert!(!dir.path().join(FILE).exists());
    }
}
