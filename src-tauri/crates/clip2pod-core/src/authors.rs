use crate::config::write_atomic;
use crate::voices::AuthorGender;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

/// A single-use author not narrated for this long is offered for cleanup.
pub const STALE_AFTER_DAYS: i64 = 90;

/// A remembered author, the gender last chosen for their articles, and how
/// much they are used.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorEntry {
    pub name: String,
    pub gender: AuthorGender,
    /// Articles narrated with this author. 0 only in a file from before use
    /// tracking; `load_authors` seeds those rows.
    #[serde(default)]
    pub uses: u32,
    /// When an article by this author was last narrated.
    #[serde(default = "Utc::now")]
    pub last_used: DateTime<Utc>,
}

impl AuthorEntry {
    /// Used once and not since the stale window: a likely one-off.
    pub fn is_stale(&self, now: DateTime<Utc>) -> bool {
        self.uses <= 1 && now - self.last_used > Duration::days(STALE_AFTER_DAYS)
    }
}

/// Load `dir/authors.json`; missing or corrupt file yields an empty list.
/// Rows from before use tracking get 1 use, last used now, and are saved
/// straight away so the date sticks.
pub fn load_authors(dir: &Path) -> Vec<AuthorEntry> {
    let mut authors: Vec<AuthorEntry> = std::fs::read_to_string(dir.join("authors.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let now = Utc::now();
    let mut seeded = false;
    for a in authors.iter_mut().filter(|a| a.uses == 0) {
        a.uses = 1;
        a.last_used = now;
        seeded = true;
    }
    if seeded {
        if let Err(e) = save_authors(dir, &authors) {
            eprintln!("failed to save seeded authors: {e}");
        }
    }
    authors
}

pub fn save_authors(dir: &Path, authors: &[AuthorEntry]) -> io::Result<()> {
    let json = serde_json::to_string_pretty(authors).map_err(io::Error::other)?;
    write_atomic(&dir.join("authors.json"), &json)
}

/// Exact (trimmed) match against a remembered author's name.
pub fn find(authors: &[AuthorEntry], name: &str) -> Option<AuthorGender> {
    let name = name.trim();
    authors.iter().find(|a| a.name == name).map(|a| a.gender)
}

/// An article by `name` was narrated with `gender`. A known author gets a use
/// and, unless `gender` is Unknown, that gender; Unknown never overwrites (clear
/// a gender in the Manage dialog instead). A new author is remembered only with
/// a real gender. Returns whether the table changed.
pub fn record_use(
    authors: &mut Vec<AuthorEntry>,
    name: &str,
    gender: AuthorGender,
    now: DateTime<Utc>,
) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    match authors.iter_mut().find(|a| a.name == name) {
        Some(entry) => {
            entry.uses += 1;
            entry.last_used = now;
            if gender != AuthorGender::Unknown {
                entry.gender = gender;
            }
            true
        }
        None if gender != AuthorGender::Unknown => {
            authors.push(AuthorEntry {
                name: name.to_string(),
                gender,
                uses: 1,
                last_used: now,
            });
            true
        }
        None => false,
    }
}

/// Set a remembered author's gender (Manage dialog), Unknown included.
pub fn set_gender(authors: &mut [AuthorEntry], name: &str, gender: AuthorGender) {
    if let Some(entry) = authors.iter_mut().find(|a| a.name == name) {
        entry.gender = gender;
    }
}

pub fn rename(authors: &mut [AuthorEntry], old: &str, new: &str) {
    let new = new.trim();
    if new.is_empty() {
        return;
    }
    if let Some(entry) = authors.iter_mut().find(|a| a.name == old) {
        entry.name = new.to_string();
    }
}

pub fn delete(authors: &mut Vec<AuthorEntry>, name: &str) {
    authors.retain(|a| a.name != name);
}

/// Fold `other` into `primary`: `other`'s row is dropped, `primary` keeps its
/// name and gender and takes on `other`'s history (uses summed, the later
/// last-used date).
pub fn merge(authors: &mut Vec<AuthorEntry>, primary: &str, other: &str) {
    if primary == other {
        return;
    }
    let Some(o) = authors.iter().position(|a| a.name == other) else {
        return;
    };
    let o = authors.remove(o);
    if let Some(p) = authors.iter_mut().find(|a| a.name == primary) {
        p.uses += o.uses;
        p.last_used = p.last_used.max(o.last_used);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn entry(name: &str, gender: AuthorGender) -> AuthorEntry {
        AuthorEntry {
            name: name.into(),
            gender,
            uses: 1,
            last_used: Utc::now(),
        }
    }

    #[test]
    fn roundtrip_save_load() {
        let dir = tempdir().unwrap();
        let mut jane = entry("Jane Doe", AuthorGender::Female);
        jane.uses = 4;
        save_authors(dir.path(), &[jane.clone()]).unwrap();
        let loaded = load_authors(dir.path());
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Jane Doe");
        assert_eq!(loaded[0].gender, AuthorGender::Female);
        assert_eq!(loaded[0].uses, 4);
        assert_eq!(loaded[0].last_used, jane.last_used);
    }

    #[test]
    fn missing_file_yields_empty() {
        let dir = tempdir().unwrap();
        assert!(load_authors(dir.path()).is_empty());
    }

    /// A file from before use tracking: rows get 1 use, last used now, and
    /// the seeded values are written back so the date doesn't move.
    #[test]
    fn old_rows_are_seeded_and_saved() {
        let dir = tempdir().unwrap();
        std::fs::write(
            dir.path().join("authors.json"),
            r#"[{"name":"Jane Doe","gender":"Female"}]"#,
        )
        .unwrap();
        let before = Utc::now();
        let loaded = load_authors(dir.path());
        assert_eq!(loaded[0].uses, 1);
        assert!(loaded[0].last_used >= before);
        let again = load_authors(dir.path());
        assert_eq!(again[0].last_used, loaded[0].last_used);
    }

    #[test]
    fn record_use_adds_new_authors_only_with_a_real_gender() {
        let now = Utc::now();
        let mut authors = Vec::new();
        assert!(!record_use(
            &mut authors,
            "Jane Doe",
            AuthorGender::Unknown,
            now
        ));
        assert!(!record_use(&mut authors, "   ", AuthorGender::Female, now));
        assert!(authors.is_empty());

        assert!(record_use(
            &mut authors,
            " Jane Doe ",
            AuthorGender::Female,
            now
        ));
        assert_eq!(authors[0].name, "Jane Doe");
        assert_eq!((authors[0].uses, authors[0].last_used), (1, now));
    }

    #[test]
    fn record_use_bumps_and_unknown_keeps_the_gender() {
        let mut authors = vec![entry("Jane Doe", AuthorGender::Female)];
        let later = Utc::now() + Duration::days(1);
        assert!(record_use(
            &mut authors,
            "Jane Doe",
            AuthorGender::Unknown,
            later
        ));
        assert_eq!(authors[0].gender, AuthorGender::Female);
        assert_eq!((authors[0].uses, authors[0].last_used), (2, later));

        record_use(&mut authors, "Jane Doe", AuthorGender::Male, later);
        assert_eq!(authors[0].gender, AuthorGender::Male);
        assert_eq!(authors[0].uses, 3);
    }

    #[test]
    fn set_gender_changes_known_authors_only() {
        let mut authors = vec![entry("Jane Doe", AuthorGender::Female)];
        set_gender(&mut authors, "Jane Doe", AuthorGender::Unknown);
        set_gender(&mut authors, "Nobody", AuthorGender::Male);
        assert_eq!(find(&authors, "Jane Doe"), Some(AuthorGender::Unknown));
        assert_eq!(authors.len(), 1);
    }

    #[test]
    fn stale_means_single_use_and_older_than_the_window() {
        let now = Utc::now();
        let mut a = entry("Jane Doe", AuthorGender::Female);
        a.last_used = now - Duration::days(STALE_AFTER_DAYS + 1);
        assert!(a.is_stale(now));
        a.uses = 2;
        assert!(!a.is_stale(now), "used twice");
        a.uses = 1;
        a.last_used = now - Duration::days(STALE_AFTER_DAYS - 1);
        assert!(!a.is_stale(now), "used recently");
    }

    #[test]
    fn find_is_exact_and_trims_whitespace() {
        let authors = vec![entry("Jane Doe", AuthorGender::Female)];
        assert_eq!(find(&authors, "  Jane Doe  "), Some(AuthorGender::Female));
        assert_eq!(find(&authors, "jane doe"), None);
    }

    #[test]
    fn merge_keeps_primary_and_takes_others_history() {
        let now = Utc::now();
        let mut jane = entry("Jane Doe", AuthorGender::Female);
        jane.uses = 3;
        jane.last_used = now - Duration::days(10);
        let mut j = entry("J. Doe", AuthorGender::Male);
        j.uses = 2;
        j.last_used = now;
        let mut authors = vec![jane, j];
        merge(&mut authors, "Jane Doe", "J. Doe");
        assert_eq!(authors.len(), 1);
        assert_eq!(find(&authors, "Jane Doe"), Some(AuthorGender::Female));
        assert_eq!((authors[0].uses, authors[0].last_used), (5, now));
        assert_eq!(find(&authors, "J. Doe"), None);
    }

    #[test]
    fn rename_and_delete() {
        let mut authors = vec![entry("Jane Doe", AuthorGender::Female)];
        rename(&mut authors, "Jane Doe", "J. Doe");
        assert_eq!(find(&authors, "J. Doe"), Some(AuthorGender::Female));
        delete(&mut authors, "J. Doe");
        assert!(authors.is_empty());
    }
}
