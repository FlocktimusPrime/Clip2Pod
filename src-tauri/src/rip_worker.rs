// RIP mode background worker: drains the rip queue one URL at a time, spawning
// yt-dlp and streaming its `--newline` progress to the frontend. What the
// output means is `clip2pod_rip::run`; this file owns the process. Lamp, queue
// and log events go through `mode::Rip` (prefixed `rip:`), and the yt-dlp
// binary is whatever the user configured (defaults to `yt-dlp` on PATH).

use crate::mode::{Mode, Rip};
use crate::state::AppState;
use clip2pod_rip::cookies::CookieFile;
use clip2pod_rip::queue::{Job, JobProgress};
use clip2pod_rip::run::{failure_detail, stderr_tail, OutputReader, Update};
use clip2pod_rip::ytdlp::build_args;
use serde::Serialize;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::UnboundedReceiver;

#[derive(Serialize, Clone)]
struct ProgressPayload {
    id: String,
    progress: JobProgress,
}

fn set_and_emit_progress(app: &AppHandle, id: &str, progress: JobProgress) {
    let state = app.state::<AppState>();
    state
        .rip_queue
        .lock()
        .unwrap()
        .set_progress(id, progress.clone());
    let _ = app.emit(
        "rip:job-progress",
        ProgressPayload {
            id: id.to_string(),
            progress,
        },
    );
}

/// The AppImage runtime exports these pointing into the squashfs mount;
/// system yt-dlp (a Python script) and the ffmpeg it spawns must not
/// inherit them or Python aborts with "No module named 'encodings'".
const HOST_ENV_POISON: [&str; 4] = ["PYTHONHOME", "PYTHONPATH", "LD_LIBRARY_PATH", "LD_PRELOAD"];

pub(crate) fn ytdlp_command(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    for var in HOST_ENV_POISON {
        cmd.env_remove(var);
    }
    // Windows: without this, a console window pops open for every job.
    // ffmpeg spawned by yt-dlp inherits the hidden console too.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Run one yt-dlp job to completion, streaming progress into the queue and
/// to the frontend. Returns a human note on success ("" or "already
/// downloaded"), stderr tail on failure.
fn run_job(app: &AppHandle, job: &Job) -> Result<String, String> {
    let (dir, template, bin) = {
        let state = app.state::<AppState>();
        (
            state.rip_output_dir(),
            state.rip_args_template(),
            state.rip_ytdlp_bin(),
        )
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    // Held for the whole function so Drop deletes the file on every return path.
    let cookie_file = job
        .cookies
        .as_ref()
        .map(|j| CookieFile::write(&j.0))
        .transpose()
        .map_err(|e| format!("cannot write cookies file: {e}"))?;
    let args = build_args(
        &template,
        &dir,
        &job.url,
        cookie_file.as_ref().map(|f| f.path()),
    )?;

    let mut child = ytdlp_command(&bin)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!("{bin} not found — install it and make sure it is on PATH")
            } else {
                format!("failed to start {bin}: {e}")
            }
        })?;

    // stderr drains on its own thread so a full pipe can't deadlock the child.
    let stderr = child.stderr.take().expect("piped stderr");
    let stderr_thread = std::thread::spawn(move || stderr_tail(BufReader::new(stderr)));

    let stdout = child.stdout.take().expect("piped stdout");
    let child = std::sync::Arc::new(std::sync::Mutex::new(child));
    {
        let state = app.state::<AppState>();
        *state.rip_running.lock().unwrap() = Some((job.id.clone(), child.clone()));
    }

    let mut output = OutputReader::default();
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        match output.line(&line) {
            Some(Update::Progress(progress)) => set_and_emit_progress(app, &job.id, progress),
            Some(Update::Filename(name)) => set_filename(app, &job.id, &name),
            None => {}
        }
    }

    let status = child.lock().unwrap().wait().map_err(|e| e.to_string())?;
    {
        let state = app.state::<AppState>();
        let mut running = state.rip_running.lock().unwrap();
        if running.as_ref().is_some_and(|(id, _)| id == &job.id) {
            *running = None;
        }
    }
    let stderr_tail = stderr_thread.join().unwrap_or_default();
    if !status.success() {
        let cookies = job.cookies.as_ref().map(|j| j.0.as_slice());
        return Err(failure_detail(&status.to_string(), &stderr_tail, cookies));
    }

    let name = {
        let state = app.state::<AppState>();
        let q = state.rip_queue.lock().unwrap();
        q.jobs()
            .iter()
            .find(|j| j.id == job.id)
            .and_then(|j| j.filename.clone())
    };
    if let Some(fixed) = name
        .as_deref()
        .map(|n| rename_feed_safe(&dir, n))
        .transpose()?
        .flatten()
    {
        set_filename(app, &job.id, &fixed);
    }

    // yt-dlp doesn't write TLEN; measure so the feed carries durations.
    clip2pod_rip::tagging::ensure_durations(&dir);
    Ok(output.note())
}

fn set_filename(app: &AppHandle, id: &str, name: &str) {
    let state = app.state::<AppState>();
    state.rip_queue.lock().unwrap().set_filename(id, name);
    Rip::emit_queue(app);
}

/// yt-dlp keeps title punctuation (a title ending in "." gives "x..mp3", which
/// the feed server refuses); rename to the same punctuation-free form narrate
/// uses. Returns the new name when it renamed. Overwriting an existing target
/// mirrors yt-dlp's own title-based dedupe.
fn rename_feed_safe(dir: &Path, name: &str) -> Result<Option<String>, String> {
    let Some(stem) = name.strip_suffix(".mp3") else {
        return Ok(None);
    };
    let safe = clip2pod_core::naming::rss_safe_stem(stem);
    if safe.is_empty() || safe == stem {
        return Ok(None);
    }
    let fixed = format!("{safe}.mp3");
    std::fs::rename(dir.join(name), dir.join(&fixed))
        .map_err(|e| format!("cannot rename to {fixed}: {e}"))?;
    Ok(Some(fixed))
}

/// Single background worker: drains the queue one job at a time, sleeping
/// on the channel until an enqueue wakes it.
pub fn spawn(app: AppHandle, mut wake: UnboundedReceiver<()>) {
    tauri::async_runtime::spawn(async move {
        while wake.recv().await.is_some() {
            loop {
                let job = {
                    let state = app.state::<AppState>();
                    let mut q = state.rip_queue.lock().unwrap();
                    q.start_next()
                };
                let Some(job) = job else { break };
                Rip::refresh(&app);

                let run_app = app.clone();
                let run_job_ref = job.clone();
                let result =
                    tauri::async_runtime::spawn_blocking(move || run_job(&run_app, &run_job_ref))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));

                // The queue decides the final status (a user stop stays
                // Cancelled); log exactly what it settled on, once.
                let settled = {
                    let state = app.state::<AppState>();
                    let mut q = state.rip_queue.lock().unwrap();
                    q.finish(&job.id, result)
                };
                if let Some(entry) = settled.as_ref().and_then(Job::log_entry) {
                    Rip::log_and_emit(&app, entry);
                }
                Rip::refresh(&app);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_feed_safe_strips_punctuation_and_leaves_safe_names() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("We_all_wish_the_ride..mp3"), b"x").unwrap();
        assert_eq!(
            rename_feed_safe(dir.path(), "We_all_wish_the_ride..mp3").unwrap(),
            Some("We_all_wish_the_ride.mp3".into())
        );
        assert!(dir.path().join("We_all_wish_the_ride.mp3").exists());
        assert!(!dir.path().join("We_all_wish_the_ride..mp3").exists());

        std::fs::write(dir.path().join("Plain_Title.mp3"), b"x").unwrap();
        assert_eq!(
            rename_feed_safe(dir.path(), "Plain_Title.mp3").unwrap(),
            None
        );
        assert_eq!(rename_feed_safe(dir.path(), "clip.webm").unwrap(), None);
        assert!(
            rename_feed_safe(dir.path(), "Gone!.mp3").is_err(),
            "missing file"
        );
    }

    #[test]
    fn ytdlp_command_strips_appimage_env() {
        let cmd = ytdlp_command("yt-dlp");
        let removed: Vec<_> = cmd
            .get_envs()
            .filter(|(_, v)| v.is_none())
            .map(|(k, _)| k.to_str().unwrap().to_string())
            .collect();
        for var in HOST_ENV_POISON {
            assert!(removed.contains(&var.to_string()), "{var} not removed");
        }
    }
}
