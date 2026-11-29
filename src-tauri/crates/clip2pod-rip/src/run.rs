// What one yt-dlp run's output means for its Job. The worker owns the
// process (spawn, wait, kill); everything here takes plain text, so the rules
// are testable without running yt-dlp.

use crate::cookies::{redact_lines, Cookie};
use crate::queue::JobProgress;
use crate::ytdlp::{parse_line, ProgressEvent};
use std::io::BufRead;

/// Lines of stderr kept for the failure message.
const STDERR_TAIL: usize = 20;

/// A change to publish for the Job.
#[derive(Debug, PartialEq)]
pub enum Update {
    Progress(JobProgress),
    Filename(String),
}

/// Reads yt-dlp's `--newline` stdout one line at a time.
#[derive(Default)]
pub struct OutputReader {
    progress: JobProgress,
    /// The last percent published, which the next step is measured from.
    shown: Option<f32>,
    skipped: bool,
}

impl OutputReader {
    /// The update this line causes, if any. Download percentages are
    /// published in whole-percent steps; plenty for a progress bar.
    pub fn line(&mut self, line: &str) -> Option<Update> {
        if line.contains("has already been downloaded") {
            self.skipped = true;
        }
        match parse_line(line)? {
            ProgressEvent::Percent { percent, speed } => {
                let step = self
                    .shown
                    .is_none_or(|p| (percent - p).abs() >= 1.0 || percent >= 100.0 && p < 100.0);
                self.progress.percent = Some(percent);
                self.progress.speed = speed;
                self.progress.stage = Some("Downloading".into());
                if step {
                    self.shown = Some(percent);
                    Some(Update::Progress(self.progress.clone()))
                } else {
                    None
                }
            }
            ProgressEvent::Stage(stage) => {
                self.progress.stage = Some(stage);
                self.progress.speed = None;
                Some(Update::Progress(self.progress.clone()))
            }
            ProgressEvent::Destination(name) => Some(Update::Filename(name)),
        }
    }

    /// The note for a successful run: "already downloaded" or nothing.
    pub fn note(&self) -> String {
        if self.skipped {
            "already downloaded".into()
        } else {
            String::new()
        }
    }
}

/// The last STDERR_TAIL lines of stderr.
pub fn stderr_tail(stderr: impl BufRead) -> Vec<String> {
    let mut tail = Vec::new();
    for line in stderr.lines().map_while(Result::ok) {
        tail.push(line);
        if tail.len() > STDERR_TAIL {
            tail.remove(0);
        }
    }
    tail
}

/// The error a failed run reports: its stderr tail, minus anything that could
/// echo a cookie (yt-dlp can print cookie-file lines, values included, on a
/// parse error); the exit status when nothing is left.
pub fn failure_detail(status: &str, tail: &[String], cookies: Option<&[Cookie]>) -> String {
    let tail = match cookies {
        Some(cookies) => redact_lines(tail, cookies),
        None => tail.to_vec(),
    };
    if tail.is_empty() {
        format!("yt-dlp exited with {status}")
    } else {
        tail.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(update: Option<Update>) -> JobProgress {
        match update {
            Some(Update::Progress(p)) => p,
            other => panic!("expected progress, got {other:?}"),
        }
    }

    #[test]
    fn percent_updates_come_in_whole_steps() {
        let mut r = OutputReader::default();
        let first = progress(r.line("[download]   0.0% of ~ 10MiB at Unknown B/s ETA Unknown"));
        assert_eq!(first.percent, Some(0.0));
        assert_eq!(first.stage.as_deref(), Some("Downloading"));
        assert!(r
            .line("[download]   0.5% of ~ 10MiB at 1.0MiB/s ETA 00:10")
            .is_none());
        let p = progress(r.line("[download]   1.2% of ~ 10MiB at 1.0MiB/s ETA 00:10"));
        assert_eq!(p.percent, Some(1.2));
        assert!(p.speed.is_some());
    }

    #[test]
    fn small_steps_still_publish_about_every_percent() {
        let mut r = OutputReader::default();
        let published: Vec<f32> = (0..=250)
            .map(|i| (i as f32 * 0.4).min(100.0))
            .filter_map(|p| {
                match r.line(&format!("[download] {p:5.1}% of 10MiB at 1MiB/s ETA 00:10")) {
                    Some(Update::Progress(p)) => p.percent,
                    _ => None,
                }
            })
            .collect();
        // Each update is at most one reported step (0.4%) past the 1% mark.
        assert!(
            published.windows(2).all(|w| w[1] - w[0] < 1.5),
            "{published:?}"
        );
        assert_eq!(published.first(), Some(&0.0));
        assert_eq!(published.last(), Some(&100.0));
    }

    #[test]
    fn reaching_100_percent_is_always_published() {
        let mut r = OutputReader::default();
        r.line("[download]  99.5% of 12.34MiB at 1.2MiB/s ETA 00:00");
        let p = progress(r.line("[download] 100% of 12.34MiB in 00:00:10 at 1.2MiB/s"));
        assert_eq!(p.percent, Some(100.0));
    }

    #[test]
    fn a_stage_keeps_the_percent_and_clears_the_speed() {
        let mut r = OutputReader::default();
        r.line("[download]  42.3% of ~  12.34MiB at    1.23MiB/s ETA 00:12");
        let p = progress(r.line("[Metadata] Adding metadata to \"x.mp3\""));
        assert_eq!(p.percent, Some(42.3));
        assert!(p.speed.is_none());
        assert_ne!(p.stage.as_deref(), Some("Downloading"));
    }

    #[test]
    fn destinations_become_filenames_and_chatter_is_ignored() {
        let mut r = OutputReader::default();
        assert!(r.line("[youtube] dQw4: Downloading webpage").is_none());
        assert_eq!(
            r.line("[ExtractAudio] Destination: /music/Some_Video.mp3"),
            Some(Update::Filename("Some_Video.mp3".into()))
        );
        assert_eq!(r.note(), "");
    }

    #[test]
    fn already_downloaded_is_noted() {
        let mut r = OutputReader::default();
        r.line("[download] /music/x.mp3 has already been downloaded");
        assert_eq!(r.note(), "already downloaded");
    }

    #[test]
    fn stderr_tail_keeps_the_last_lines() {
        let text: String = (1..=25).map(|i| format!("line {i}\n")).collect();
        let tail = stderr_tail(text.as_bytes());
        assert_eq!(tail.len(), STDERR_TAIL);
        assert_eq!(tail[0], "line 6");
        assert_eq!(tail[STDERR_TAIL - 1], "line 25");
    }

    #[test]
    fn failure_detail_redacts_cookies_and_falls_back_to_the_status() {
        let cookie = Cookie {
            domain: ".youtube.com".into(),
            host_only: false,
            path: "/".into(),
            secure: true,
            expiration_date: None,
            name: "SID".into(),
            value: "secret-value-123".into(),
        };
        let tail = vec![
            "ERROR: bad line secret-value-123".to_string(),
            "ERROR: Sign in to confirm you're not a bot".to_string(),
        ];
        assert_eq!(
            failure_detail("exit code: 1", &tail, Some(std::slice::from_ref(&cookie))),
            "ERROR: Sign in to confirm you're not a bot"
        );
        assert_eq!(failure_detail("exit code: 1", &tail, None), tail.join("\n"));
        assert_eq!(
            failure_detail(
                "exit code: 1",
                &tail[..1],
                Some(std::slice::from_ref(&cookie))
            ),
            "yt-dlp exited with exit code: 1"
        );
    }
}
