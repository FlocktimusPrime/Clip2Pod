use crate::voices::{AuthorGender, CyclingState, VoiceInfo};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

/// Narrate's persisted settings. `enabled_voices: None` and `custom_junk: None`
/// mean "using defaults" (computed from the voice list / junk defaults).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub output_dir: Option<PathBuf>,
    pub prefix_c2p: bool,
    pub author_gender: AuthorGender,
    pub enabled_voices: Option<HashSet<String>>,
    pub custom_junk: Option<Vec<String>>,
    pub cycling: CyclingState,
    pub cached_voices: Vec<VoiceInfo>,
    /// Keys this struct doesn't own, kept across saves. Older installs stored
    /// the app-wide settings here, and an older build still reads them: losing
    /// `feed_lan` would switch LAN sharing back on there.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            output_dir: None,
            prefix_c2p: false,
            author_gender: AuthorGender::Unknown,
            enabled_voices: None,
            custom_junk: None,
            cycling: CyclingState::default(),
            cached_voices: Vec::new(),
            other: serde_json::Map::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogStatus {
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: DateTime<Utc>,
    pub status: LogStatus,
    pub title: String,
    /// Page the article came from, so a failed narration can be clipped
    /// again. None for pasted text and for rows logged before it was kept.
    #[serde(default)]
    pub source_url: Option<String>,
    pub voice: String,
    pub filename: String,
    pub detail: String,
}

/// Platform config dir, e.g. %APPDATA%\Clip2Pod or ~/.config/Clip2Pod.
pub fn default_config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Clip2Pod")
}

/// Default episode folder when none is configured:
/// ~/Documents/Clip2Pod Feeds/Narrated (home, then the current dir, if there
/// is no Documents folder). Rip's default is the `Ripped` sibling.
pub fn default_output_dir() -> PathBuf {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Clip2Pod Feeds")
        .join("Narrated")
}

/// Write via a temp file and rename, so a crash can't leave half a file.
pub fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_output_dir_is_the_narrated_feed_folder() {
        assert!(default_output_dir().ends_with("Clip2Pod Feeds/Narrated"));
    }

    #[test]
    fn log_rows_without_a_source_url_still_load() {
        let row: LogEntry = serde_json::from_str(
            r#"{"timestamp":"2026-01-01T00:00:00Z","status":"Failed","title":"t","voice":"v","filename":"t.mp3","detail":"boom"}"#,
        )
        .unwrap();
        assert!(row.source_url.is_none());
    }
}
