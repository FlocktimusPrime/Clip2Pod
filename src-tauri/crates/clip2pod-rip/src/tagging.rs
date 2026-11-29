// Reading and fixing the ID3 tags yt-dlp's --embed-metadata writes (a COMM
// description, a TXXX:purl source URL, no TLEN).

use id3::TagLike;
use std::path::Path;

/// A ripped episode's feed description: the video description plus its source
/// URL, so the link shows even in apps that only display the description.
pub fn feed_description(tag: &id3::Tag) -> Option<String> {
    match (read_summary(tag), source_url(tag)) {
        (Some(summary), Some(url)) => Some(format!("{summary}\n\nSource: {url}")),
        (Some(summary), None) => Some(summary),
        (None, Some(url)) => Some(format!("Source: {url}")),
        (None, None) => None,
    }
}

fn read_summary(tag: &id3::Tag) -> Option<String> {
    // ffmpeg writes the video description as a COMM frame whose description
    // field varies; prefer an explicit "summary", else take any non-empty one.
    let comments: Vec<_> = tag.comments().collect();
    comments
        .iter()
        .find(|c| c.description == "summary")
        .or_else(|| comments.iter().find(|c| !c.text.trim().is_empty()))
        .map(|c| c.text.clone())
        .filter(|s| !s.trim().is_empty())
}

/// The video URL.
pub fn source_url(tag: &id3::Tag) -> Option<String> {
    // WOAF is the proper frame; ffmpeg maps yt-dlp's `purl` metadata to a
    // TXXX user text frame instead, so accept both.
    tag.get("WOAF")
        .and_then(|f| f.content().link())
        .map(str::to_string)
        .or_else(|| {
            tag.extended_texts()
                .find(|t| t.description.eq_ignore_ascii_case("purl"))
                .map(|t| t.value.trim_end_matches('\0').to_string())
        })
        .filter(|u| !u.is_empty())
}

/// Write a TLEN frame onto every mp3 in `dir` that lacks one, measuring with
/// mp3-duration. Best-effort: unreadable files are skipped. Returns how many
/// files were updated. Called by the worker after each finished download so
/// the feed can carry <itunes:duration> (yt-dlp doesn't write TLEN).
pub fn ensure_durations(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut updated = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mp3"))
        {
            continue;
        }
        let mut tag = match id3::Tag::read_from_path(&path) {
            Ok(t) => t,
            Err(e) if matches!(e.kind, id3::ErrorKind::NoTag) => id3::Tag::new(),
            Err(_) => continue,
        };
        if tag.duration().is_some() {
            continue;
        }
        let Ok(duration) = mp3_duration::from_path(&path) else {
            continue;
        };
        tag.set_duration(duration.as_millis() as u32);
        if tag.write_to_path(&path, id3::Version::Id3v24).is_ok() {
            updated += 1;
        }
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn fake_mp3(dir: &Path, name: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        let mut bytes = vec![0xFF, 0xFB, 0x90, 0x00];
        bytes.extend(std::iter::repeat_n(0u8, 128));
        std::fs::write(&path, &bytes).unwrap();
        path
    }

    fn comment(description: &str, text: &str) -> id3::Frame {
        id3::frame::Comment {
            lang: "eng".into(),
            description: description.into(),
            text: text.into(),
        }
        .into()
    }

    #[test]
    fn reads_ffmpeg_style_comment_and_purl() {
        let mut tag = id3::Tag::new();
        tag.add_frame(comment("", "The description."));
        tag.add_frame(id3::frame::ExtendedText {
            description: "purl".into(),
            value: "https://youtu.be/old".into(),
        });
        assert_eq!(source_url(&tag).as_deref(), Some("https://youtu.be/old"));
        assert_eq!(
            feed_description(&tag).as_deref(),
            Some("The description.\n\nSource: https://youtu.be/old")
        );
    }

    #[test]
    fn prefers_woaf_over_purl_and_summary_comment_over_first() {
        let mut tag = id3::Tag::new();
        tag.add_frame(comment("other", "wrong"));
        tag.add_frame(comment("summary", "right"));
        tag.add_frame(id3::Frame::with_content(
            "WOAF",
            id3::Content::Link("https://example.com/woaf".into()),
        ));
        tag.add_frame(id3::frame::ExtendedText {
            description: "purl".into(),
            value: "https://example.com/purl".into(),
        });
        assert_eq!(
            source_url(&tag).as_deref(),
            Some("https://example.com/woaf")
        );
        assert!(feed_description(&tag).unwrap().starts_with("right\n\n"));
    }

    #[test]
    fn description_is_url_only_without_a_summary() {
        let mut tag = id3::Tag::new();
        assert!(feed_description(&tag).is_none());
        tag.add_frame(id3::Frame::with_content(
            "WOAF",
            id3::Content::Link("https://example.com/x".into()),
        ));
        assert_eq!(
            feed_description(&tag).as_deref(),
            Some("Source: https://example.com/x")
        );
    }

    #[test]
    fn ensure_durations_keeps_an_existing_duration() {
        let dir = tempdir().unwrap();
        let tagged = fake_mp3(dir.path(), "tagged.mp3");
        let mut tag = id3::Tag::new();
        tag.set_duration(5_000);
        tag.write_to_path(&tagged, id3::Version::Id3v24).unwrap();
        // Fake frames: mp3-duration may or may not read them; either way the
        // call must not panic and the tagged file keeps its duration.
        fake_mp3(dir.path(), "bare.mp3");
        ensure_durations(dir.path());
        let tag = id3::Tag::read_from_path(&tagged).unwrap();
        assert_eq!(tag.duration(), Some(5_000));
    }
}
