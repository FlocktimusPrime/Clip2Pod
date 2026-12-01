//! Each Mode's shelf: the flat folder of mp3 episodes behind its podcast
//! feed. Scanning, the RSS document, safe names and deletion are the same for
//! both Modes; the Mode supplies its folder, channel text and how to read a
//! description and link from its own tags.

use crate::mode::Mode;
use crate::state::AppState;
use clip2pod_core::tts::xml_escape;
use id3::TagLike;
use std::collections::HashSet;
use std::path::Path;
use std::time::SystemTime;

pub struct Episode {
    pub title: String,        // ID3 title, fallback: filename stem
    pub filename: String,     // bare filename, no path
    pub size: u64,            // bytes, for enclosure length
    pub modified: SystemTime, // pubDate
    pub artist: Option<String>,
    pub description: Option<String>,
    pub link: Option<String>,
    pub duration_ms: Option<u32>,
}

fn is_mp3(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp3"))
}

/// Non-recursive scan for `*.mp3`, newest first. Tag reads are best-effort:
/// an unreadable tag still yields an episode with a filename-stem title.
/// The feed uses this: an unreadable shelf serves as an empty feed.
pub fn scan<M: Mode>(dir: &Path) -> Vec<Episode> {
    try_scan::<M>(dir).unwrap_or_default()
}

/// `scan` for the UI, which must not show an unreadable shelf as an empty one.
/// A missing folder whose parent exists is a shelf no job has written to yet
/// (workers create it lazily), so it is empty. A missing parent (unplugged
/// drive, moved folder) or any other read error is reported.
pub fn try_scan<M: Mode>(dir: &Path) -> Result<Vec<Episode>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && dir.parent().is_some_and(Path::is_dir) =>
        {
            return Ok(Vec::new());
        }
        Err(e) => return Err(format!("Can't read {}: {e}", dir.display())),
    };
    let mut episodes: Vec<Episode> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !is_mp3(&path) {
                return None;
            }
            let meta = entry.metadata().ok()?;
            let filename = path.file_name()?.to_str()?.to_string();
            let stem = path.file_stem()?.to_str()?.to_string();
            let tag = id3::Tag::read_from_path(&path).ok();
            Some(Episode {
                title: tag
                    .as_ref()
                    .and_then(|t| t.title())
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .unwrap_or(stem),
                // Empty tag strings read as absent: an empty TPE1 must not
                // surface as an empty <itunes:author/> in the RSS.
                artist: tag
                    .as_ref()
                    .and_then(|t| t.artist())
                    .filter(|a| !a.is_empty())
                    .map(str::to_string),
                description: tag.as_ref().and_then(M::feed_description),
                link: tag.as_ref().and_then(M::source_url),
                duration_ms: tag.as_ref().and_then(|t| t.duration()),
                size: meta.len(),
                modified: meta.modified().ok()?,
                filename,
            })
        })
        .collect();
    episodes.sort_by_key(|e| std::cmp::Reverse(e.modified));
    Ok(episodes)
}

/// RFC 3986 path-segment percent-encoding (unreserved chars pass through).
fn encode_path_segment(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            let hex = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A bare name inside the shelf: no separators, no `..`, not empty.
fn is_flat_name(name: &str) -> bool {
    !(name.is_empty() || name.contains('/') || name.contains('\\') || name.contains(".."))
}

/// Percent-decode a requested audio filename; None for malformed encoding or
/// anything that could escape the shelf (the caller answers 400).
pub fn decode_audio_name(raw: &str) -> Option<String> {
    percent_decode(raw).filter(|name| is_flat_name(name))
}

fn format_duration(ms: u32) -> String {
    let secs = ms / 1000;
    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

/// The full RSS 2.0 document (iTunes namespace). `base_url` has no trailing
/// slash, e.g. `http://192.168.1.20:4738/tts/<token>`.
pub fn rss<M: Mode>(episodes: &[Episode], base_url: &str) -> String {
    let mut items = String::new();
    for ep in episodes {
        let pub_date = chrono::DateTime::<chrono::Utc>::from(ep.modified).to_rfc2822();
        items.push_str("<item>");
        items.push_str(&format!("<title>{}</title>", xml_escape(&ep.title)));
        if let Some(description) = &ep.description {
            items.push_str(&format!(
                "<description>{}</description>",
                xml_escape(description)
            ));
        }
        if let Some(url) = &ep.link {
            items.push_str(&format!("<link>{}</link>", xml_escape(url)));
        }
        if let Some(artist) = &ep.artist {
            items.push_str(&format!(
                "<itunes:author>{}</itunes:author>",
                xml_escape(artist)
            ));
        }
        if let Some(ms) = ep.duration_ms {
            items.push_str(&format!(
                "<itunes:duration>{}</itunes:duration>",
                format_duration(ms)
            ));
        }
        items.push_str(&format!(
            r#"<enclosure url="{base_url}/audio/{}" length="{}" type="audio/mpeg"/>"#,
            encode_path_segment(&ep.filename),
            ep.size
        ));
        items.push_str(&format!(
            r#"<guid isPermaLink="false">{}</guid>"#,
            xml_escape(&ep.filename)
        ));
        items.push_str(&format!("<pubDate>{pub_date}</pubDate>"));
        items.push_str("</item>");
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel><title>{}</title><description>{}</description><link>{base_url}/feed.xml</link><language>en</language><itunes:image href="{base_url}/{}"/>{items}</channel></rss>"#,
        M::CHANNEL_TITLE,
        M::CHANNEL_DESCRIPTION,
        M::COVER_FILE,
    )
}

/// How many episodes the feed lists.
pub fn count<M: Mode>(state: &AppState) -> usize {
    scan::<M>(&M::shelf_dir(state)).len()
}

/// Delete one episode, unless the name leaves the shelf or isn't an mp3, or
/// a queued or in-flight Job will write it.
pub fn delete<M: Mode>(state: &AppState, filename: &str) -> Result<(), String> {
    if !is_flat_name(filename) || !is_mp3(Path::new(filename)) {
        return Err("bad filename".into());
    }
    if M::reserved(state).contains(filename) {
        return Err("that file is still being written".into());
    }
    std::fs::remove_file(M::shelf_dir(state).join(filename)).map_err(|e| e.to_string())
}

/// Delete every episode the feed lists, except files reserved by queued or
/// in-flight Jobs (an active Job must never lose its output mid-write).
pub fn delete_all<M: Mode>(state: &AppState) -> Result<usize, String> {
    let dir = M::shelf_dir(state);
    let reserved: HashSet<String> = M::reserved(state);
    let mut deleted = 0;
    let mut failed = Vec::new();
    for episode in scan::<M>(&dir) {
        if reserved.contains(&episode.filename) {
            continue;
        }
        match std::fs::remove_file(dir.join(&episode.filename)) {
            Ok(()) => deleted += 1,
            Err(_) => failed.push(episode.filename),
        }
    }
    if failed.is_empty() {
        Ok(deleted)
    } else {
        Err(format!(
            "deleted {deleted}, but could not delete: {}",
            failed.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::{Narrate, Rip};
    use std::time::Duration;
    use tempfile::tempdir;

    fn ep(title: &str, filename: &str) -> Episode {
        Episode {
            title: title.into(),
            filename: filename.into(),
            size: 1234,
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(1_750_000_000),
            artist: None,
            description: None,
            link: None,
            duration_ms: None,
        }
    }

    fn fake_mp3(dir: &Path, name: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        let mut bytes = vec![0xFF, 0xFB, 0x90, 0x00];
        bytes.extend(std::iter::repeat_n(0u8, 128));
        std::fs::write(&path, &bytes).unwrap();
        path
    }

    #[test]
    fn scan_missing_dir_is_empty() {
        assert!(scan::<Narrate>(Path::new("/no/such/dir")).is_empty());
    }

    #[test]
    fn try_scan_not_yet_created_shelf_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(try_scan::<Rip>(&dir.path().join("Rip")).unwrap().is_empty());
    }

    #[test]
    fn try_scan_reports_a_shelf_whose_parent_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let Err(err) = try_scan::<Rip>(&dir.path().join("gone").join("Rip")) else {
            panic!("a shelf under a missing folder must be an error, not empty");
        };
        assert!(err.contains("Can't read"), "{err}");
    }

    #[test]
    fn scan_reads_tags_and_sorts_newest_first() {
        let dir = tempdir().unwrap();
        let old = fake_mp3(dir.path(), "old.mp3");
        let mut tag = id3::Tag::new();
        tag.set_title("Old Article");
        tag.set_artist("Jane");
        tag.set_duration(90_000);
        tag.add_frame(id3::Frame::with_content(
            "WOAF",
            id3::Content::Link("https://example.com/old".into()),
        ));
        tag.write_to_path(&old, id3::Version::Id3v24).unwrap();
        fake_mp3(dir.path(), "untagged.mp3");
        fake_mp3(dir.path(), "not-audio.txt");
        let past = SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(past)
            .unwrap();

        let eps = scan::<Narrate>(dir.path());
        assert_eq!(eps.len(), 2);
        assert_eq!(eps[0].filename, "untagged.mp3");
        assert_eq!(eps[0].title, "untagged"); // filename stem fallback
        assert!(eps[0].description.is_none());
        assert!(eps[0].size > 0);
        let old_ep = &eps[1];
        assert_eq!(old_ep.title, "Old Article");
        assert_eq!(old_ep.artist.as_deref(), Some("Jane"));
        assert_eq!(old_ep.link.as_deref(), Some("https://example.com/old"));
        assert_eq!(
            old_ep.description.as_deref(),
            Some("https://example.com/old")
        );
        assert_eq!(old_ep.duration_ms, Some(90_000));
        // The same file reads through the Rip rules too.
        let rip = scan::<Rip>(dir.path());
        assert_eq!(
            rip[1].description.as_deref(),
            Some("Source: https://example.com/old")
        );
    }

    #[test]
    fn scan_treats_empty_title_and_artist_as_absent() {
        let dir = tempdir().unwrap();
        let path = fake_mp3(dir.path(), "empty-title.mp3");
        let mut tag = id3::Tag::new();
        tag.set_title("");
        tag.set_artist("");
        tag.write_to_path(&path, id3::Version::Id3v24).unwrap();

        let eps = scan::<Rip>(dir.path());
        assert_eq!(eps[0].title, "empty-title");
        assert!(eps[0].artist.is_none());
        assert!(!rss::<Rip>(&eps, "http://h").contains("itunes:author"));
    }

    #[test]
    fn rss_escapes_and_encodes() {
        let eps = vec![ep("Tom & <Jerry>", "tom & jerry.mp3")];
        let xml = rss::<Narrate>(&eps, "http://192.168.1.5:4738/tts/t");
        assert!(xml.contains("<title>Tom &amp; &lt;Jerry&gt;</title>"));
        assert!(xml.contains(r#"url="http://192.168.1.5:4738/tts/t/audio/tom%20%26%20jerry.mp3""#));
        assert!(xml.contains(r#"length="1234""#));
        assert!(xml.contains(r#"<guid isPermaLink="false">tom &amp; jerry.mp3</guid>"#));
        assert!(xml.contains("<pubDate>"));
        assert!(xml.contains(r#"<itunes:image href="http://192.168.1.5:4738/tts/t/cover.png"/>"#));
        assert!(xml.contains("<title>Clip2Pod Narrated</title>"));
    }

    #[test]
    fn each_mode_names_its_channel_and_cover() {
        let xml = rss::<Rip>(&[], "http://h");
        assert!(xml.starts_with(r#"<?xml version="1.0" encoding="UTF-8"?>"#));
        assert!(xml.contains("<title>Clip2Pod Ripped</title>"));
        assert!(xml.contains("<description>Audio ripped by Clip2Pod</description>"));
        assert!(xml.contains(r#"<itunes:image href="http://h/cover.jpg"/>"#));
        assert!(!xml.contains("<item>"));
        let xml = rss::<Narrate>(&[], "http://h");
        assert!(xml.contains("<description>Articles narrated by Clip2Pod</description>"));
    }

    #[test]
    fn rss_omits_absent_optional_elements() {
        let xml = rss::<Narrate>(&[ep("T", "t.mp3")], "http://h");
        let items = &xml[xml.find("<item>").unwrap()..];
        assert!(!items.contains("<description>"));
        assert!(!items.contains("<link>"));
        assert!(!items.contains("<itunes:author>"));
        assert!(!items.contains("<itunes:duration>"));
    }

    #[test]
    fn rss_renders_optional_elements() {
        let mut e = ep("T", "t.mp3");
        e.artist = Some("Jane".into());
        e.description = Some("A & B\nline two".into());
        e.link = Some("https://example.com/x?a=1&b=2".into());
        e.duration_ms = Some(3_723_000); // 1h 2m 3s
        let xml = rss::<Narrate>(&[e], "http://h");
        assert!(xml.contains("<description>A &amp; B\nline two</description>"));
        assert!(xml.contains("<link>https://example.com/x?a=1&amp;b=2</link>"));
        assert!(xml.contains("<itunes:author>Jane</itunes:author>"));
        assert!(xml.contains("<itunes:duration>01:02:03</itunes:duration>"));
    }

    #[test]
    fn decode_audio_name_roundtrips_and_rejects_traversal() {
        assert_eq!(
            decode_audio_name("tom%20%26%20jerry.mp3").as_deref(),
            Some("tom & jerry.mp3")
        );
        assert_eq!(decode_audio_name("plain.mp3").as_deref(), Some("plain.mp3"));
        assert!(decode_audio_name("..%2fCargo.toml").is_none());
        assert!(decode_audio_name("a/b.mp3").is_none());
        assert!(decode_audio_name("a%5Cb.mp3").is_none()); // backslash
        assert!(decode_audio_name("..").is_none());
        assert!(decode_audio_name("").is_none());
        assert!(decode_audio_name("bad%zz").is_none()); // invalid hex
    }
}
