use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Rip's persisted settings. `output_dir: None` means "use the default
/// (~/Documents/Clip2Pod Feeds/Ripped)"; `args_template: None` means "use
/// DEFAULT_ARGS".
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub output_dir: Option<PathBuf>,
    pub args_template: Option<String>,
    /// yt-dlp executable. `None` means "use `yt-dlp` from PATH"; set an absolute
    /// path to pin a specific build (e.g. a nightly release).
    pub ytdlp_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogStatus {
    Queued,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: DateTime<Utc>,
    pub status: LogStatus,
    /// Video title once known, otherwise the URL.
    pub title: String,
    pub detail: String,
}

/// Default episode folder: ~/Documents/Clip2Pod Feeds/Ripped (home, then the
/// current dir, if there is no Documents folder). Narrate's default is the
/// `Narrated` sibling.
pub fn default_output_dir() -> PathBuf {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Clip2Pod Feeds")
        .join("Ripped")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_output_dir_ends_with_app_folder() {
        assert!(default_output_dir().ends_with("Clip2Pod Feeds/Ripped"));
    }
}
