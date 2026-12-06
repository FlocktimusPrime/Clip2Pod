use crate::settings::Settings;
use crate::store;
use clip2pod_core::authors::AuthorEntry;
use clip2pod_core::config::Config;
use clip2pod_core::queue::Queue;
use clip2pod_core::voices::VoiceInfo;
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedSender;

pub struct AppState {
    pub config_dir: PathBuf,
    pub config: Mutex<Config>,
    /// App-wide settings, in `config_dir/settings.json`.
    pub settings: Mutex<Settings>,
    /// Recognized authors: gender remembered per author name, for pre-filling
    /// the MetaBar gender picker on future articles. Persisted separately
    /// (`authors.json`) since it's a distinct concern from `Config`.
    pub authors: Mutex<Vec<AuthorEntry>>,
    pub queue: Mutex<Queue>,
    /// Held across each read-modify-write of the narrate log.json.
    pub log_lock: Mutex<()>,
    /// Filtered narration catalog (English, non-cartoon).
    pub voices: Mutex<Vec<VoiceInfo>>,
    /// Wakes the TTS worker when jobs are enqueued.
    pub wake_worker: UnboundedSender<()>,
    /// (job id, cancel flag) for the render in flight, if any. Each job gets a
    /// fresh flag, so a stop meant for one job can never cancel the next; the
    /// synth loop checks it between chunks.
    pub running: Mutex<Option<(String, Arc<AtomicBool>)>>,
    /// Secret path segment shared by both LAN feeds (see feed.rs).
    pub feed_token: Mutex<String>,
    /// The LAN feed server while sharing is on (see feed::start / feed::stop).
    pub feed_server: Mutex<Option<Arc<crate::feed::FeedServer>>>,
    /// Pairing code the browser extension must send with every capture.
    pub capture_token: Mutex<String>,

    // --- RIP mode (yt-dlp) ---
    /// `config_dir/rip/` — keeps the rip config.json and log.json out of the
    /// narrate ones.
    pub rip_config_dir: PathBuf,
    pub rip_config: Mutex<clip2pod_rip::config::Config>,
    pub rip_queue: Mutex<clip2pod_rip::queue::Queue>,
    /// Held across each read-modify-write of the rip log.json: the enqueue
    /// path and the worker both write it.
    pub rip_log_lock: Mutex<()>,
    /// Wakes the yt-dlp worker when jobs are enqueued.
    pub rip_wake: UnboundedSender<()>,
    /// (job id, child handle) for the in-flight yt-dlp process, if any. Shared
    /// between the worker (which waits on it) and the stop command (which kills
    /// it).
    pub rip_running: Mutex<Option<(String, Arc<Mutex<Child>>)>>,
}

impl AppState {
    /// Effective enabled set: explicit config selection, or the spec default
    /// (standard en-US voices) when the user never customized it.
    pub fn enabled_set(&self) -> HashSet<String> {
        let cfg = self.config.lock().unwrap();
        match &cfg.enabled_voices {
            Some(set) => set.clone(),
            None => {
                let voices = self.voices.lock().unwrap();
                clip2pod_core::voices::default_enabled(&voices)
            }
        }
    }

    /// Effective episode folder: configured dir, or the platform default.
    /// Takes the config lock — callers must not hold it (std Mutex is not
    /// reentrant).
    pub fn output_dir(&self) -> PathBuf {
        self.config
            .lock()
            .unwrap()
            .output_dir
            .clone()
            .unwrap_or_else(clip2pod_core::config::default_output_dir)
    }

    pub fn save_config(&self) {
        let cfg = self.config.lock().unwrap();
        if let Err(e) = store::save_json(&self.config_dir, store::CONFIG_FILE, &*cfg) {
            eprintln!("failed to save config: {e}");
        }
    }

    pub fn save_settings(&self) {
        let settings = self.settings.lock().unwrap();
        if let Err(e) = settings.save(&self.config_dir) {
            eprintln!("failed to save settings: {e}");
        }
    }

    pub fn save_authors(&self) {
        let authors = self.authors.lock().unwrap();
        if let Err(e) = clip2pod_core::authors::save_authors(&self.config_dir, &authors) {
            eprintln!("failed to save authors: {e}");
        }
    }

    /// Effective rip episode folder: configured dir, or the platform default.
    pub fn rip_output_dir(&self) -> PathBuf {
        self.rip_config
            .lock()
            .unwrap()
            .output_dir
            .clone()
            .unwrap_or_else(clip2pod_rip::config::default_output_dir)
    }

    /// Effective yt-dlp args template: configured, or the bundled default.
    pub fn rip_args_template(&self) -> String {
        self.rip_config
            .lock()
            .unwrap()
            .args_template
            .clone()
            .unwrap_or_else(|| clip2pod_rip::ytdlp::DEFAULT_ARGS.to_string())
    }

    /// yt-dlp executable to spawn: the configured path, or `yt-dlp` from PATH.
    pub fn rip_ytdlp_bin(&self) -> String {
        self.rip_config
            .lock()
            .unwrap()
            .ytdlp_path
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "yt-dlp".to_string())
    }

    pub fn save_rip_config(&self) {
        let cfg = self.rip_config.lock().unwrap();
        if let Err(e) = store::save_json(&self.rip_config_dir, store::CONFIG_FILE, &*cfg) {
            eprintln!("failed to save rip config: {e}");
        }
    }
}
