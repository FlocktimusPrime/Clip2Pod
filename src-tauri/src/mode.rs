//! The two modes, NARRATE and RIP, behind one interface. Everything here used to
//! exist twice (worker.rs / rip_worker.rs, commands.rs / rip_commands.rs) with
//! only the event prefix and config dir changed. A `Mode` supplies those
//! per-mode facts; the lamp, queue and log plumbing is written once below.
//!
//! Naming rule (see CLAUDE.md): narrate events keep bare names, rip events are
//! prefixed `rip:`. For events, `EVENT_PREFIX` is the only place that rule
//! lives.

use crate::state::AppState;
use crate::store;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, Runtime};

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", content = "queued")]
pub enum Lamp {
    Idle,
    Queued(usize),
    OnAir,
}

impl Lamp {
    /// From a queue's `lamp()` counts: (is_processing, queued_count).
    pub fn from_counts((processing, queued): (bool, usize)) -> Self {
        if processing {
            Lamp::OnAir
        } else if queued > 0 {
            Lamp::Queued(queued)
        } else {
            Lamp::Idle
        }
    }
}

pub trait Mode {
    /// Prepended to every event this mode emits: "" (narrate) or "rip:".
    const EVENT_PREFIX: &'static str;
    type Job: Serialize + Clone;
    type LogEntry: Serialize + DeserializeOwned + Clone;

    /// (is_processing, queued_count) from this mode's queue.
    fn lamp_counts(state: &AppState) -> (bool, usize);
    fn jobs(state: &AppState) -> Vec<Self::Job>;
    /// Cancel every Queued job and return the log rows for them.
    fn cancel_queued(state: &AppState) -> Vec<Self::LogEntry>;
    /// Directory holding this mode's log.json.
    fn log_dir(state: &AppState) -> &Path;
    /// Guards this mode's log.json read-modify-writes.
    fn log_lock(state: &AppState) -> &Mutex<()>;
    /// Rows sharing a key are one row: a new one replaces the old. None means
    /// every row is new (narrate logs only settled jobs, once each).
    fn log_key(entry: &Self::LogEntry) -> Option<&str>;
    /// Whether a row matches a lowercase search `q`.
    fn log_matches(entry: &Self::LogEntry, q: &str) -> bool;
    /// Nudge this mode's worker to drain its queue.
    fn wake(state: &AppState);

    /// First path segment of this mode's feed URL.
    const FEED: &'static str;
    const CHANNEL_TITLE: &'static str;
    const CHANNEL_DESCRIPTION: &'static str;
    /// Cover art path under the feed, and its media type.
    const COVER_FILE: &'static str;
    const COVER_TYPE: &'static str;
    /// The folder holding this mode's episodes.
    fn shelf_dir(state: &AppState) -> PathBuf;
    /// Episode files that queued or in-flight Jobs will write.
    fn reserved(state: &AppState) -> HashSet<String>;
    fn cover(state: &AppState) -> Vec<u8>;
    /// An episode's feed description, from the tags this mode writes.
    fn feed_description(tag: &id3::Tag) -> Option<String>;
    fn source_url(tag: &id3::Tag) -> Option<String>;

    /// Full event name for this mode, e.g. `event("lamp")` → "rip:lamp".
    fn event(name: &str) -> String {
        format!("{}{name}", Self::EVENT_PREFIX)
    }

    fn emit_lamp<R: Runtime>(app: &AppHandle<R>) {
        let lamp = Lamp::from_counts(Self::lamp_counts(&app.state::<AppState>()));
        let _ = app.emit(&Self::event("lamp"), lamp);
    }

    fn emit_queue<R: Runtime>(app: &AppHandle<R>) {
        let jobs = Self::jobs(&app.state::<AppState>());
        let _ = app.emit(&Self::event("queue-changed"), jobs);
    }

    /// The queue changed: push the lamp and the job list to the UI.
    fn refresh<R: Runtime>(app: &AppHandle<R>) {
        Self::emit_lamp(app);
        Self::emit_queue(app);
    }

    /// Jobs were added (or re-added): refresh the UI and wake the worker.
    fn enqueued<R: Runtime>(app: &AppHandle<R>) {
        Self::refresh(app);
        Self::wake(&app.state::<AppState>());
    }

    /// Persist the row at the top of the log, replacing the row with the same
    /// `log_key` if there is one, then tell the UI: `log-updated` when a row
    /// was replaced, else `log-appended`. A write failure is reported but
    /// doesn't stop the event: the UI still shows the outcome.
    fn log_and_emit<R: Runtime>(app: &AppHandle<R>, entry: Self::LogEntry) {
        let state = app.state::<AppState>();
        let dir = Self::log_dir(&state);
        let _guard = Self::log_lock(&state).lock().unwrap();
        let key = Self::log_key(&entry);
        let same = |e: &Self::LogEntry| key.is_some() && Self::log_key(e) == key;
        let replaced = store::upsert_log(dir, entry.clone(), same).unwrap_or_else(|e| {
            eprintln!("failed to write log in {}: {e}", dir.display());
            false
        });
        let name = if replaced {
            "log-updated"
        } else {
            "log-appended"
        };
        let _ = app.emit(&Self::event(name), entry);
    }

    /// The log, newest first, filtered to rows matching `query`
    /// (case-insensitive); everything when `query` is blank.
    fn query_log(state: &AppState, query: &str) -> Vec<Self::LogEntry> {
        let log: Vec<Self::LogEntry> = store::load_log(Self::log_dir(state));
        if query.trim().is_empty() {
            return log;
        }
        let q = query.to_lowercase();
        log.into_iter()
            .filter(|e| Self::log_matches(e, &q))
            .collect()
    }

    fn clear_log(state: &AppState) -> Result<(), String> {
        let _guard = Self::log_lock(state).lock().unwrap();
        store::clear_log(Self::log_dir(state)).map_err(|e| e.to_string())
    }

    /// Cancel every Queued job (the Processing one is untouched), log one
    /// Cancelled row per job, and refresh the lamp and queue.
    fn clear_pending<R: Runtime>(app: &AppHandle<R>) {
        let rows = Self::cancel_queued(&app.state::<AppState>());
        for row in rows {
            Self::log_and_emit(app, row);
        }
        Self::refresh(app);
    }
}

pub struct Narrate;

impl Mode for Narrate {
    const EVENT_PREFIX: &'static str = "";
    type Job = clip2pod_core::queue::Job;
    type LogEntry = clip2pod_core::config::LogEntry;

    fn lamp_counts(state: &AppState) -> (bool, usize) {
        state.queue.lock().unwrap().lamp()
    }
    fn jobs(state: &AppState) -> Vec<Self::Job> {
        state.queue.lock().unwrap().jobs().to_vec()
    }
    fn cancel_queued(state: &AppState) -> Vec<Self::LogEntry> {
        let cancelled = state.queue.lock().unwrap().clear_pending();
        cancelled.iter().filter_map(Self::Job::log_entry).collect()
    }
    fn log_dir(state: &AppState) -> &Path {
        &state.config_dir
    }
    fn log_lock(state: &AppState) -> &Mutex<()> {
        &state.log_lock
    }
    fn log_key(_: &Self::LogEntry) -> Option<&str> {
        None
    }
    fn log_matches(entry: &Self::LogEntry, q: &str) -> bool {
        [Some(&entry.title), entry.source_url.as_ref()]
            .into_iter()
            .flatten()
            .any(|f| f.to_lowercase().contains(q))
    }
    fn wake(state: &AppState) {
        let _ = state.wake_worker.send(());
    }

    const FEED: &'static str = "tts";
    const CHANNEL_TITLE: &'static str = "Clip2Pod Narrated";
    const CHANNEL_DESCRIPTION: &'static str = "Articles narrated by Clip2Pod";
    const COVER_FILE: &'static str = "cover.png";
    const COVER_TYPE: &'static str = "image/png";
    fn shelf_dir(state: &AppState) -> PathBuf {
        state.output_dir()
    }
    fn reserved(state: &AppState) -> HashSet<String> {
        state.queue.lock().unwrap().reserved_filenames().into_iter().collect()
    }
    fn cover(_: &AppState) -> Vec<u8> {
        crate::feed::COVER_TTS.to_vec()
    }
    fn feed_description(tag: &id3::Tag) -> Option<String> {
        clip2pod_core::tagging::feed_description(tag)
    }
    fn source_url(tag: &id3::Tag) -> Option<String> {
        clip2pod_core::tagging::source_url(tag)
    }
}

pub struct Rip;

impl Mode for Rip {
    const EVENT_PREFIX: &'static str = "rip:";
    type Job = clip2pod_rip::queue::Job;
    type LogEntry = clip2pod_rip::config::LogEntry;

    fn lamp_counts(state: &AppState) -> (bool, usize) {
        state.rip_queue.lock().unwrap().lamp()
    }
    fn jobs(state: &AppState) -> Vec<Self::Job> {
        state.rip_queue.lock().unwrap().jobs().to_vec()
    }
    fn cancel_queued(state: &AppState) -> Vec<Self::LogEntry> {
        let cancelled = state.rip_queue.lock().unwrap().clear_pending();
        cancelled.iter().filter_map(Self::Job::log_entry).collect()
    }
    fn log_dir(state: &AppState) -> &Path {
        &state.rip_config_dir
    }
    fn log_lock(state: &AppState) -> &Mutex<()> {
        &state.rip_log_lock
    }
    /// One row per job: the Queued row is replaced when the job settles.
    fn log_key(entry: &Self::LogEntry) -> Option<&str> {
        Some(&entry.job_id)
    }
    fn log_matches(entry: &Self::LogEntry, q: &str) -> bool {
        [&entry.title, &entry.url]
            .iter()
            .any(|f| f.to_lowercase().contains(q))
    }
    fn wake(state: &AppState) {
        let _ = state.rip_wake.send(());
    }

    const FEED: &'static str = "video";
    const CHANNEL_TITLE: &'static str = "Clip2Pod Ripped";
    const CHANNEL_DESCRIPTION: &'static str = "Audio ripped by Clip2Pod";
    const COVER_FILE: &'static str = "cover.jpg";
    const COVER_TYPE: &'static str = "image/jpeg";
    fn shelf_dir(state: &AppState) -> PathBuf {
        state.rip_output_dir()
    }
    fn reserved(state: &AppState) -> HashSet<String> {
        state.rip_queue.lock().unwrap().reserved_filenames().into_iter().collect()
    }
    /// The user's `cover.jpg` in the shelf, so artwork can change without a
    /// rebuild; else the bundled one.
    fn cover(state: &AppState) -> Vec<u8> {
        std::fs::read(Self::shelf_dir(state).join(Self::COVER_FILE))
            .unwrap_or_else(|_| crate::feed::COVER_VIDEO.to_vec())
    }
    fn feed_description(tag: &id3::Tag) -> Option<String> {
        clip2pod_rip::tagging::feed_description(tag)
    }
    fn source_url(tag: &id3::Tag) -> Option<String> {
        clip2pod_rip::tagging::source_url(tag)
    }
}

impl Rip {
    /// Close the Queued rows an earlier run left in the log at `dir`. The queue
    /// lives in memory, so those jobs are gone and their rows would otherwise
    /// say Queued forever. Call at startup, before anything else writes the log.
    pub fn close_orphan_rows(dir: &Path) {
        use clip2pod_rip::config::{LogEntry, LogStatus};
        let mut log: Vec<LogEntry> = store::load_log(dir);
        let mut closed = false;
        for row in log.iter_mut().filter(|r| r.status == LogStatus::Queued) {
            row.status = LogStatus::Cancelled;
            row.detail = "App closed before rip".into();
            closed = true;
        }
        if closed {
            if let Err(e) = store::save_log(dir, &log) {
                eprintln!("failed to close orphan rows in {}: {e}", dir.display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clip2pod_core::voices::{Gender, VoiceInfo};
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};
    use tauri::test::{mock_app, MockRuntime};
    use tauri::{App, Listener};

    const EVENTS: [&str; 8] = [
        "lamp",
        "queue-changed",
        "log-appended",
        "log-updated",
        "rip:lamp",
        "rip:queue-changed",
        "rip:log-appended",
        "rip:log-updated",
    ];

    type Seen = Arc<Mutex<Vec<(String, Value)>>>;

    /// A mock app with a real AppState whose config dirs live in `dir`, and
    /// a recorder for every lamp/queue/log event of both modes.
    fn app_in(dir: &Path) -> (App<MockRuntime>, Seen) {
        let rip_dir = dir.join("rip");
        std::fs::create_dir_all(&rip_dir).unwrap();
        let (wake_worker, _) = tokio::sync::mpsc::unbounded_channel();
        let (rip_wake, _) = tokio::sync::mpsc::unbounded_channel();
        let app = mock_app();
        app.manage(AppState {
            config_dir: dir.to_path_buf(),
            config: Mutex::new(Default::default()),
            settings: Mutex::new(Default::default()),
            authors: Mutex::new(Vec::new()),
            queue: Mutex::new(Default::default()),
            log_lock: Mutex::new(()),
            voices: Mutex::new(Vec::new()),
            wake_worker,
            running: Mutex::new(None),
            feed_token: Mutex::new(String::new()),
            feed_server: Mutex::new(None),
            capture_token: Mutex::new(String::new()),
            rip_config_dir: rip_dir,
            rip_config: Mutex::new(Default::default()),
            rip_queue: Mutex::new(Default::default()),
            rip_log_lock: Mutex::new(()),
            rip_wake,
            rip_running: Mutex::new(None),
        });
        let seen: Seen = Arc::default();
        for name in EVENTS {
            let seen = seen.clone();
            app.listen_any(name, move |e| {
                let payload = serde_json::from_str(e.payload()).unwrap();
                seen.lock().unwrap().push((name.to_string(), payload));
            });
        }
        (app, seen)
    }

    fn names(seen: &Seen) -> Vec<String> {
        seen.lock()
            .unwrap()
            .iter()
            .map(|(n, _)| n.clone())
            .collect()
    }

    fn voice() -> VoiceInfo {
        VoiceInfo {
            name: "Microsoft Guy".into(),
            short_name: "en-US-GuyNeural".into(),
            gender: Gender::Male,
            locale: "en-US".into(),
            language: "en".into(),
            country: "US".into(),
            category: "General".into(),
        }
    }

    #[test]
    fn lamp_from_counts() {
        assert_eq!(Lamp::from_counts((false, 0)), Lamp::Idle);
        assert_eq!(Lamp::from_counts((false, 3)), Lamp::Queued(3));
        assert_eq!(Lamp::from_counts((true, 3)), Lamp::OnAir);
    }

    #[test]
    fn narrate_events_are_bare_and_rip_events_are_prefixed() {
        let dir = tempfile::tempdir().unwrap();
        let (app, seen) = app_in(dir.path());
        let handle = app.handle();

        Narrate::emit_lamp(handle);
        Narrate::emit_queue(handle);
        assert_eq!(names(&seen), ["lamp", "queue-changed"]);

        seen.lock().unwrap().clear();
        Rip::emit_lamp(handle);
        Rip::emit_queue(handle);
        assert_eq!(names(&seen), ["rip:lamp", "rip:queue-changed"]);
    }

    #[test]
    fn emitted_lamp_follows_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let (app, seen) = app_in(dir.path());
        let handle = app.handle();
        let state = handle.state::<AppState>();
        {
            let mut q = state.rip_queue.lock().unwrap();
            q.enqueue("https://youtu.be/a", None).unwrap();
            q.enqueue("https://youtu.be/b", None).unwrap();
        }
        Rip::emit_lamp(handle);
        state.rip_queue.lock().unwrap().start_next();
        Rip::emit_lamp(handle);

        let payloads: Vec<Value> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|(_, p)| p.clone())
            .collect();
        assert_eq!(
            payloads,
            [
                json!({"state": "Queued", "queued": 2}),
                json!({"state": "OnAir"})
            ]
        );
    }

    #[test]
    fn rip_clear_pending_logs_and_persists_one_cancelled_row_per_job() {
        let dir = tempfile::tempdir().unwrap();
        let (app, seen) = app_in(dir.path());
        let handle = app.handle();
        let state = handle.state::<AppState>();
        {
            let mut q = state.rip_queue.lock().unwrap();
            q.enqueue("https://youtu.be/a", None).unwrap();
            q.enqueue("https://youtu.be/b", None).unwrap();
        }

        Rip::clear_pending(handle);

        assert_eq!(
            names(&seen),
            [
                "rip:log-appended",
                "rip:log-appended",
                "rip:lamp",
                "rip:queue-changed"
            ]
        );
        let first = seen.lock().unwrap()[0].1.clone();
        assert_eq!(first["status"], "Cancelled");
        assert_eq!(first["detail"], "Cancelled");
        assert_eq!(first["url"], "https://youtu.be/a");
        assert_eq!(first["title"], "");
        assert_eq!(seen.lock().unwrap()[2].1, json!({"state": "Idle"}));

        assert_eq!(Rip::query_log(&state, "").len(), 2);
        assert!(
            Narrate::query_log(&state, "").is_empty(),
            "narrate log untouched"
        );
    }

    #[test]
    fn narrate_clear_pending_logs_title_voice_and_filename() {
        let dir = tempfile::tempdir().unwrap();
        let (app, seen) = app_in(dir.path());
        let handle = app.handle();
        let state = handle.state::<AppState>();
        state
            .queue
            .lock()
            .unwrap()
            .enqueue("Talk", "a", "text", voice(), "Talk.mp3", None);

        Narrate::clear_pending(handle);

        assert_eq!(names(&seen), ["log-appended", "lamp", "queue-changed"]);
        let row = seen.lock().unwrap()[0].1.clone();
        assert_eq!(row["status"], "Cancelled");
        assert_eq!(row["title"], "Talk");
        assert_eq!(row["voice"], "en-US-GuyNeural");
        assert_eq!(row["filename"], "Talk.mp3");
        assert_eq!(Narrate::query_log(&state, "").len(), 1);
        assert!(Rip::query_log(&state, "").is_empty(), "rip log untouched");
    }

    fn rip_row(
        job_id: &str,
        url: &str,
        title: &str,
        status: clip2pod_rip::config::LogStatus,
    ) -> clip2pod_rip::config::LogEntry {
        clip2pod_rip::config::LogEntry {
            timestamp: chrono::Utc::now(),
            status,
            job_id: job_id.into(),
            url: url.into(),
            title: title.into(),
            detail: String::new(),
        }
    }

    #[test]
    fn query_log_matches_title_or_url_case_insensitively_and_clear_empties_it() {
        use clip2pod_rip::config::LogStatus::Done;
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = app_in(dir.path());
        let handle = app.handle();
        Rip::log_and_emit(handle, rip_row("1", "https://youtu.be/a", "Big Talk", Done));
        Rip::log_and_emit(handle, rip_row("2", "https://vimeo.com/b", "", Done));
        let state = handle.state::<AppState>();
        let hits = Rip::query_log(&state, "TALK");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Big Talk");
        let hits = Rip::query_log(&state, "Vimeo");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].job_id, "2");
        assert_eq!(Rip::query_log(&state, "   ").len(), 2);

        Rip::clear_log(&state).unwrap();
        assert!(Rip::query_log(&state, "").is_empty());
    }

    /// The enqueue path writes a Queued row; settling (worker or Clear
    /// pending) replaces it, so each job keeps one row carrying URL and title.
    #[test]
    fn rip_job_keeps_one_row_from_queued_to_settled() {
        let dir = tempfile::tempdir().unwrap();
        let (app, seen) = app_in(dir.path());
        let handle = app.handle();
        let state = handle.state::<AppState>();
        let (a, b) = {
            let mut q = state.rip_queue.lock().unwrap();
            let a = q.enqueue("https://youtu.be/a", None).unwrap();
            let b = q.enqueue("https://youtu.be/b", None).unwrap();
            (a, b)
        };
        for (id, url) in [(&a, "https://youtu.be/a"), (&b, "https://youtu.be/b")] {
            let row = rip_row(id, url, "", clip2pod_rip::config::LogStatus::Queued);
            Rip::log_and_emit(handle, row);
        }

        // a runs and finishes, as the worker does it.
        let settled = {
            let mut q = state.rip_queue.lock().unwrap();
            q.start_next().unwrap();
            q.set_filename(&a, "Talk.mp3");
            q.finish(&a, Ok(String::new())).unwrap()
        };
        Rip::log_and_emit(handle, settled.log_entry().unwrap());
        // b is still queued when the user clears pending.
        Rip::clear_pending(handle);

        let log = Rip::query_log(&state, "");
        let rows: Vec<_> = log
            .iter()
            .map(|r| (r.job_id.as_str(), r.status, &*r.url, &*r.title))
            .collect();
        use clip2pod_rip::config::LogStatus::{Cancelled, Done};
        assert_eq!(
            rows,
            [
                (b.as_str(), Cancelled, "https://youtu.be/b", ""),
                (a.as_str(), Done, "https://youtu.be/a", "Talk.mp3"),
            ]
        );
        let log_events: Vec<String> = names(&seen)
            .into_iter()
            .filter(|n| n.starts_with("rip:log"))
            .collect();
        assert_eq!(
            log_events,
            [
                "rip:log-appended",
                "rip:log-appended",
                "rip:log-updated",
                "rip:log-updated"
            ]
        );
    }

    #[test]
    fn close_orphan_rows_cancels_queued_rows_only() {
        use clip2pod_rip::config::LogStatus::{Cancelled, Done, Queued};
        let dir = tempfile::tempdir().unwrap();
        let rows = [
            rip_row("1", "https://youtu.be/a", "", Queued),
            rip_row("2", "https://youtu.be/b", "B.mp3", Done),
        ];
        store::save_log(dir.path(), &rows).unwrap();

        Rip::close_orphan_rows(dir.path());

        let log: Vec<clip2pod_rip::config::LogEntry> = store::load_log(dir.path());
        assert_eq!(log[0].status, Cancelled);
        assert_eq!(log[0].detail, "App closed before rip");
        assert_eq!(log[1].status, Done);
        assert_eq!(log[1].detail, "");
    }

    /// Rows from before one row per job have no job_id: the whole old log
    /// reads as empty, and the next write replaces it.
    #[test]
    fn old_rip_log_without_job_ids_reads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let old = r#"[{"timestamp":"2026-11-29T10:00:00Z","status":"Queued","title":"https://youtu.be/a","detail":""},
                     {"timestamp":"2026-11-29T10:01:00Z","status":"Done","title":"A.mp3","detail":""}]"#;
        std::fs::write(dir.path().join("log.json"), old).unwrap();
        let log: Vec<clip2pod_rip::config::LogEntry> = store::load_log(dir.path());
        assert!(log.is_empty());
    }
}
