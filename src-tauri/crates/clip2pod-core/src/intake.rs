//! Narrate intake: a submitted script becomes a job's text, voice and filename.
//! Pure apart from checking the filename against the episode folder. The shell
//! holds the locks and does the queue write.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use crate::naming;
use crate::textclean;
use crate::voices::{self, AuthorGender, CyclingState, VoiceInfo};

/// What the editor submitted.
pub struct Request {
    pub text: String,
    pub title: String,
    pub author: String,
    pub filename_title: String,
    pub source_url: Option<String>,
}

/// Where the voice and the filename come from.
pub struct Settings<'a> {
    pub voices: &'a [VoiceInfo],
    pub enabled: &'a HashSet<String>,
    pub author_gender: AuthorGender,
    pub prefix: bool,
}

/// Everything `Queue::enqueue` takes.
pub struct Planned {
    pub title: String,
    pub author: String,
    pub narration: String,
    pub voice: VoiceInfo,
    pub filename: String,
    pub source_url: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Nothing left to read once the text is cleaned.
    Empty,
    /// The voice catalog has not loaded yet.
    NoVoices,
    /// No enabled voice of the author's gender.
    NoVoiceForGender,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::Empty => "nothing to narrate: the script is empty after cleaning",
            Error::NoVoices => "voice list not loaded yet",
            Error::NoVoiceForGender => {
                "no enabled voice matches the author gender — enable more voices"
            }
        })
    }
}

/// Clean the script, pick a voice (advancing `cycling`), and reserve a filename
/// in `dir` that is neither taken on disk nor in `reserved`.
pub fn plan(
    req: Request,
    settings: &Settings<'_>,
    cycling: &mut CyclingState,
    dir: &Path,
    reserved: &[String],
) -> Result<Planned, Error> {
    let cleaned = textclean::clean_for_tts(&req.text);
    if cleaned.trim().is_empty() {
        return Err(Error::Empty);
    }
    if settings.voices.is_empty() {
        return Err(Error::NoVoices);
    }
    let voice = voices::pick_voice(
        settings.voices,
        settings.enabled,
        settings.author_gender,
        cycling,
    )
    .ok_or(Error::NoVoiceForGender)?;
    let narration = textclean::narration_text(&cleaned, &req.title, &req.author);
    let filename = naming::output_filename(dir, &req.filename_title, settings.prefix, reserved);
    Ok(Planned {
        title: req.title,
        author: req.author,
        narration,
        voice,
        filename,
        source_url: req.source_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voices::Gender;

    fn voice(short: &str, gender: Gender) -> VoiceInfo {
        VoiceInfo {
            name: format!("Microsoft {short}"),
            short_name: short.to_string(),
            gender,
            locale: "en-US".to_string(),
            language: "en".to_string(),
            country: "US".to_string(),
            category: "General".to_string(),
        }
    }

    fn request(text: &str) -> Request {
        Request {
            text: text.to_string(),
            title: "Story".to_string(),
            author: "Ann".to_string(),
            filename_title: "Story".to_string(),
            source_url: Some("https://example.com/story".to_string()),
        }
    }

    /// A folder that does not exist, so no filename is taken on disk.
    fn nowhere() -> &'static Path {
        Path::new("clip2pod-intake-test-no-such-dir")
    }

    #[test]
    fn a_script_empty_after_cleaning_is_refused() {
        let voices = vec![voice("en-US-JennyNeural", Gender::Female)];
        let enabled = voices.iter().map(|v| v.short_name.clone()).collect();
        let settings = Settings {
            voices: &voices,
            enabled: &enabled,
            author_gender: AuthorGender::Unknown,
            prefix: false,
        };
        let err = plan(
            request("   \n\t  "),
            &settings,
            &mut CyclingState::default(),
            nowhere(),
            &[],
        );
        assert_eq!(err.err(), Some(Error::Empty));
    }

    #[test]
    fn nothing_is_planned_before_the_voice_catalog_loads() {
        let enabled = HashSet::new();
        let settings = Settings {
            voices: &[],
            enabled: &enabled,
            author_gender: AuthorGender::Unknown,
            prefix: false,
        };
        let err = plan(
            request("Some words."),
            &settings,
            &mut CyclingState::default(),
            nowhere(),
            &[],
        );
        assert_eq!(err.err(), Some(Error::NoVoices));
    }

    #[test]
    fn a_gender_with_no_enabled_voice_is_refused() {
        let voices = vec![voice("en-US-JennyNeural", Gender::Female)];
        let enabled = voices.iter().map(|v| v.short_name.clone()).collect();
        let settings = Settings {
            voices: &voices,
            enabled: &enabled,
            author_gender: AuthorGender::Male,
            prefix: false,
        };
        let err = plan(
            request("Some words."),
            &settings,
            &mut CyclingState::default(),
            nowhere(),
            &[],
        );
        assert_eq!(err.err(), Some(Error::NoVoiceForGender));
    }

    #[test]
    fn plan_carries_the_title_source_and_an_enabled_voice() {
        let voices = vec![
            voice("en-US-JennyNeural", Gender::Female),
            voice("en-US-GuyNeural", Gender::Male),
        ];
        let enabled = ["en-US-JennyNeural".to_string()].into_iter().collect();
        let settings = Settings {
            voices: &voices,
            enabled: &enabled,
            author_gender: AuthorGender::Female,
            prefix: false,
        };
        let p = plan(
            request("Some words."),
            &settings,
            &mut CyclingState::default(),
            nowhere(),
            &[],
        )
        .ok()
        .unwrap();
        assert_eq!(p.voice.short_name, "en-US-JennyNeural");
        assert_eq!(p.title, "Story");
        assert_eq!(p.author, "Ann");
        assert_eq!(p.source_url.as_deref(), Some("https://example.com/story"));
        assert_eq!(p.filename, "Story.mp3");
    }

    #[test]
    fn the_filename_avoids_queued_names_and_takes_the_prefix() {
        let voices = vec![voice("en-US-JennyNeural", Gender::Female)];
        let enabled = voices.iter().map(|v| v.short_name.clone()).collect();
        let settings = Settings {
            voices: &voices,
            enabled: &enabled,
            author_gender: AuthorGender::Unknown,
            prefix: true,
        };
        let reserved = ["C2P_Story.mp3".to_string()];
        let p = plan(
            request("Some words."),
            &settings,
            &mut CyclingState::default(),
            nowhere(),
            &reserved,
        )
        .ok()
        .unwrap();
        assert_eq!(p.filename, "C2P_Story 2.mp3");
    }
}
