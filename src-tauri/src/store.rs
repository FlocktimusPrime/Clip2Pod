//! The JSON files in a config dir: each mode's config.json and its capped
//! log.json, plus the app's settings.json. Writes are atomic; a missing or
//! corrupt file reads as the default.

use clip2pod_core::config::write_atomic;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::io;
use std::path::Path;

pub const CONFIG_FILE: &str = "config.json";
const LOG_FILE: &str = "log.json";
const LOG_CAP: usize = 200;

pub fn load_json<T: DeserializeOwned + Default>(dir: &Path, file: &str) -> T {
    std::fs::read_to_string(dir.join(file))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_json<T: Serialize>(dir: &Path, file: &str, value: &T) -> io::Result<()> {
    let json = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    write_atomic(&dir.join(file), &json)
}

/// The log in `dir`, newest first.
pub fn load_log<T: DeserializeOwned>(dir: &Path) -> Vec<T> {
    load_json(dir, LOG_FILE)
}

/// Add an entry at the front, keeping only the newest LOG_CAP.
pub fn append_log<T: Serialize + DeserializeOwned>(dir: &Path, entry: T) -> io::Result<()> {
    let mut log = load_log(dir);
    log.insert(0, entry);
    log.truncate(LOG_CAP);
    let json = serde_json::to_string(&log).map_err(io::Error::other)?;
    write_atomic(&dir.join(LOG_FILE), &json)
}

pub fn clear_log(dir: &Path) -> io::Result<()> {
    write_atomic(&dir.join(LOG_FILE), "[]")
}

#[cfg(test)]
mod tests {
    use super::*;
    use clip2pod_core::config::Config;
    use tempfile::tempdir;

    #[test]
    fn missing_or_corrupt_file_yields_the_default() {
        let dir = tempdir().unwrap();
        assert!(load_json::<Config>(dir.path(), CONFIG_FILE)
            .enabled_voices
            .is_none());
        std::fs::write(dir.path().join(CONFIG_FILE), "{not json").unwrap();
        assert!(!load_json::<Config>(dir.path(), CONFIG_FILE).prefix_c2p);
    }

    #[test]
    fn config_roundtrip() {
        let dir = tempdir().unwrap();
        // A key from before settings.json must survive load + save.
        std::fs::write(dir.path().join(CONFIG_FILE), r#"{"feed_lan":false}"#).unwrap();
        let mut c: Config = load_json(dir.path(), CONFIG_FILE);
        c.prefix_c2p = true;
        c.custom_junk = Some(vec!["sponsored".to_string()]);
        c.cycling.male_idx = 3;
        save_json(dir.path(), CONFIG_FILE, &c).unwrap();
        let loaded: Config = load_json(dir.path(), CONFIG_FILE);
        assert!(loaded.prefix_c2p);
        assert_eq!(loaded.custom_junk, c.custom_junk);
        assert_eq!(loaded.cycling.male_idx, 3);
        assert_eq!(loaded.other["feed_lan"], false);
    }

    #[test]
    fn log_appends_newest_first_and_caps() {
        let dir = tempdir().unwrap();
        for i in 0..(LOG_CAP + 5) {
            append_log(dir.path(), i).unwrap();
        }
        let log: Vec<usize> = load_log(dir.path());
        assert_eq!(log.len(), LOG_CAP);
        assert_eq!(log[0], LOG_CAP + 4);
    }

    #[test]
    fn clear_log_empties() {
        let dir = tempdir().unwrap();
        append_log(dir.path(), 1).unwrap();
        clear_log(dir.path()).unwrap();
        assert!(load_log::<usize>(dir.path()).is_empty());
    }
}
