//! YouTube addresses.

use url::Url;

/// A YouTube video a web search returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Video {
    pub id: String,
    pub title: String,
}

impl Video {
    pub(crate) fn from_result(url: &str, title: &str) -> Option<Self> {
        Some(Self { id: youtube_id(url)?, title: title.trim().trim_end_matches("- YouTube").trim().to_string() })
    }

    /// The video's page.
    pub fn url(&self) -> String {
        format!("https://www.youtube.com/watch?v={}", self.id)
    }
}

/// The video id of a YouTube video's address; `None` for any other page, a channel or a playlist.
pub fn youtube_id(address: &str) -> Option<String> {
    let url = Url::parse(address).ok().filter(|url| url.scheme() == "https" || url.scheme() == "http")?;
    let id = match url.host_str()? {
        "youtu.be" => url.path_segments()?.next()?.to_string(),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" => {
            let mut path = url.path_segments()?;
            match path.next()? {
                "watch" => url.query_pairs().find(|(key, _)| key == "v")?.1.into_owned(),
                "shorts" | "embed" | "live" => path.next()?.to_string(),
                _ => return None,
            }
        }
        _ => return None,
    };
    (id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_video_pages_of_youtube_itself_have_an_id() {
        for ok in ["https://www.youtube.com/watch?t=3&v=abc_efg-ijk", "https://youtu.be/abc_efg-ijk?si=x", "https://m.youtube.com/shorts/abc_efg-ijk"] {
            assert_eq!(youtube_id(ok).as_deref(), Some("abc_efg-ijk"), "{ok}");
        }
        for bad in ["https://www.youtube.com/@channel", "https://youtube.com.evil.example/watch?v=abc_efg-ijk", "javascript:alert(1)", "https://youtu.be/<b>"] {
            assert_eq!(youtube_id(bad), None, "{bad}");
        }
    }
}
