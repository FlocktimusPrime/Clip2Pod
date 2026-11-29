//! App-wide settings: neither mode's, so the shell owns them.

use crate::store;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

const FILE: &str = "settings.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// Launch with the main window hidden — tray icon only.
    pub start_minimized: bool,
    /// None = user hasn't answered the first-run prompt yet.
    pub launch_at_startup: Option<bool>,
    /// Serve the podcast feeds on the LAN. None = never set; the shell decides
    /// (on for existing installs).
    pub feed_lan: Option<bool>,
}

impl Settings {
    /// Installs from before settings.json kept these fields in narrate's
    /// config.json, so read them from there until settings.json exists.
    pub fn load(dir: &Path) -> Self {
        let file = if dir.join(FILE).exists() {
            FILE
        } else {
            store::CONFIG_FILE
        };
        store::load_json(dir, file)
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        store::save_json(dir, FILE, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn migrates_from_config_json_then_ignores_it() {
        let dir = tempdir().unwrap();
        let config = dir.path().join(store::CONFIG_FILE);
        std::fs::write(
            &config,
            r#"{"prefix_c2p":true,"theme":"light","start_minimized":true,
                "launch_at_startup":false,"feed_lan":true}"#,
        )
        .unwrap();

        let s = Settings::load(dir.path());
        assert_eq!(s.theme, Theme::Light);
        assert!(s.start_minimized);
        assert_eq!(s.launch_at_startup, Some(false));
        assert_eq!(s.feed_lan, Some(true));
        s.save(dir.path()).unwrap();

        std::fs::write(&config, "{}").unwrap();
        assert_eq!(Settings::load(dir.path()).theme, Theme::Light);
    }

    #[test]
    fn fresh_install_gets_defaults() {
        let dir = tempdir().unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.theme, Theme::Dark);
        assert!(!s.start_minimized);
        assert!(s.launch_at_startup.is_none() && s.feed_lan.is_none());
    }
}
