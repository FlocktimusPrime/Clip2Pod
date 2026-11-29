use id3::TagLike;
use std::path::Path;

/// Write ID3v2.4 tags: Title, Artist, Album (always "Clip2Pod"), a Comment
/// recording the narrating voice, and — when available — a summary comment,
/// source-URL WOAF frame and TLEN duration for the podcast feed.
/// Best-effort — callers log and continue on error.
pub fn tag_mp3(
    path: &Path,
    title: &str,
    artist: &str,
    voice: &str,
    summary: &str,
    source_url: Option<&str>,
    duration_ms: Option<u32>,
) -> Result<(), id3::Error> {
    let mut tag = id3::Tag::read_from_path(path).unwrap_or_default();
    tag.set_title(title);
    tag.set_artist(artist);
    tag.set_album("Clip2Pod");
    tag.add_frame(id3::frame::Comment {
        lang: "eng".to_string(),
        description: "voice".to_string(),
        text: format!("Narrated by {voice}"),
    });
    if !summary.is_empty() {
        tag.add_frame(id3::frame::Comment {
            lang: "eng".to_string(),
            description: "summary".to_string(),
            text: summary.to_string(),
        });
    }
    if let Some(url) = source_url {
        tag.add_frame(id3::Frame::with_content(
            "WOAF",
            id3::Content::Link(url.to_string()),
        ));
    }
    if let Some(ms) = duration_ms {
        tag.set_duration(ms);
    }
    tag.write_to_path(path, id3::Version::Id3v24)
}

/// A narrated episode's feed description: the summary, voice and source URL
/// that `tag_mp3` wrote, one per line. Empty frames count as absent.
pub fn feed_description(tag: &id3::Tag) -> Option<String> {
    let comment = |description: &str| {
        tag.comments()
            .find(|c| c.description == description)
            .map(|c| c.text.clone())
            .filter(|s| !s.is_empty())
    };
    let lines: Vec<String> = [comment("summary"), comment("voice"), source_url(tag)]
        .into_iter()
        .flatten()
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The article URL from the WOAF frame.
pub fn source_url(tag: &id3::Tag) -> Option<String> {
    tag.get("WOAF")
        .and_then(|f| f.content().link())
        .filter(|u| !u.is_empty())
        .map(str::to_string)
}

/// Frame-accurate MP3 duration in milliseconds; None on any failure
/// (measurement must never block tagging).
pub fn mp3_duration_ms(path: &Path) -> Option<u32> {
    mp3_duration::from_path(path)
        .ok()
        .map(|d| d.as_millis().min(u128::from(u32::MAX)) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use id3::TagLike;
    use tempfile::tempdir;

    fn fake_mp3(dir: &std::path::Path) -> std::path::PathBuf {
        let path = dir.join("song.mp3");
        // minimal fake MP3: a single MPEG frame sync header + padding
        let mut bytes = vec![0xFF, 0xFB, 0x90, 0x00];
        bytes.extend(std::iter::repeat(0u8).take(128));
        std::fs::write(&path, &bytes).unwrap();
        path
    }

    #[test]
    fn writes_and_reads_back_tags() {
        let dir = tempdir().unwrap();
        let path = fake_mp3(dir.path());

        tag_mp3(
            &path,
            "My Title",
            "Jane Doe",
            "en-US-GuyNeural",
            "A short summary.",
            Some("https://example.com/article"),
            Some(83_000),
        )
        .unwrap();

        let tag = id3::Tag::read_from_path(&path).unwrap();
        assert_eq!(tag.title(), Some("My Title"));
        assert_eq!(tag.artist(), Some("Jane Doe"));
        assert_eq!(tag.album(), Some("Clip2Pod"));
        let comments: Vec<_> = tag.comments().collect();
        assert!(comments.iter().any(|c| c.text.contains("en-US-GuyNeural")));
        assert!(comments
            .iter()
            .any(|c| c.description == "summary" && c.text == "A short summary."));
        let woaf = tag.get("WOAF").and_then(|f| f.content().link());
        assert_eq!(woaf, Some("https://example.com/article"));
        assert_eq!(tag.duration(), Some(83_000));
    }

    #[test]
    fn optional_frames_omitted_when_absent() {
        let dir = tempdir().unwrap();
        let path = fake_mp3(dir.path());

        tag_mp3(&path, "T", "A", "v", "", None, None).unwrap();

        let tag = id3::Tag::read_from_path(&path).unwrap();
        assert!(tag.get("WOAF").is_none());
        assert!(tag.duration().is_none());
        assert!(!tag.comments().any(|c| c.description == "summary"));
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
    fn feed_description_lists_summary_voice_and_url() {
        let mut tag = id3::Tag::new();
        assert!(feed_description(&tag).is_none());
        tag.add_frame(comment("voice", "Narrated by en-US-JennyNeural"));
        assert_eq!(
            feed_description(&tag).as_deref(),
            Some("Narrated by en-US-JennyNeural")
        );
        tag.add_frame(comment("summary", "The gist."));
        tag.add_frame(id3::Frame::with_content(
            "WOAF",
            id3::Content::Link("https://example.com/x".into()),
        ));
        assert_eq!(
            feed_description(&tag).as_deref(),
            Some("The gist.\nNarrated by en-US-JennyNeural\nhttps://example.com/x")
        );
        assert_eq!(source_url(&tag).as_deref(), Some("https://example.com/x"));
    }

    #[test]
    fn empty_frames_are_absent() {
        let mut tag = id3::Tag::new();
        tag.add_frame(comment("summary", ""));
        tag.add_frame(id3::Frame::with_content(
            "WOAF",
            id3::Content::Link(String::new()),
        ));
        assert!(feed_description(&tag).is_none());
        assert!(source_url(&tag).is_none());
    }
}
