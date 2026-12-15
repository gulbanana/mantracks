//! The persisted library: every release seen, read marks, manual merge/split overrides and
//! settings; and the feed computed from it.
//!
//! **Merging.** Series from any sources are grouped into logical titles by union–find over:
//! a shared normalised title (main or alternative), a shared cross-site id (AniList, MangaUpdates,
//! MAL), and manual links. A series the user split off takes no part in automatic merging, only
//! in manual links. Within a title, releases with the same normalised chapter number are one feed
//! entry.
//!
//! **Read state.** Marks are stored per `(series as one source knows it, chapter)` with a time,
//! and an entry reads them across every series of its title, newest wins. So a chapter read on one
//! site stays read when another site releases it later, and marks survive merges and splits.
//! Without a mark, an entry is read when any source says it is (a source's own read markers).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::{Release, SeriesRef, SourceId, normalize_title};

/// Releases older than this are dropped on ingest.
pub const RETENTION_DAYS: i64 = 120;
/// Normalised titles shorter than this don't merge automatically (`"ok"`, `"1"`).
const MIN_MERGE_TITLE: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadMark {
    pub read: bool,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Sources to fetch. Missing means enabled.
    #[serde(default)]
    pub disabled: BTreeSet<SourceId>,
    /// Translation languages to keep, ISO 639-1 (`"en"`). Empty keeps every language.
    #[serde(default = "default_langs")]
    pub langs: Vec<String>,
    /// Which source's link a feed row opens first, when a chapter is on several.
    #[serde(default = "default_order")]
    pub source_order: Vec<SourceId>,
    /// Show only unread entries.
    #[serde(default = "yes")]
    pub unread_only: bool,
}

fn default_langs() -> Vec<String> {
    vec!["en".into()]
}
fn default_order() -> Vec<SourceId> {
    vec![SourceId::MangaDex, SourceId::Comix, SourceId::Dynasty]
}
fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings { disabled: BTreeSet::new(), langs: default_langs(), source_order: default_order(), unread_only: true }
    }
}

impl Settings {
    pub fn enabled(&self, s: SourceId) -> bool {
        !self.disabled.contains(&s)
    }

    pub fn rank(&self, s: SourceId) -> usize {
        self.source_order.iter().position(|&o| o == s).unwrap_or(usize::MAX)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    /// By [`Release::key`].
    #[serde(default)]
    pub releases: BTreeMap<String, Release>,
    /// By `"{series ref key}#{chapter key}"`.
    #[serde(default)]
    pub reads: BTreeMap<String, ReadMark>,
    /// Manual merges.
    #[serde(default)]
    pub links: Vec<(SeriesRef, SeriesRef)>,
    /// Series excluded from automatic merging.
    #[serde(default)]
    pub splits: BTreeSet<SeriesRef>,
    /// When each source last fetched successfully, unix seconds.
    #[serde(default)]
    pub fetched_at: BTreeMap<SourceId, i64>,
    #[serde(default)]
    pub settings: Settings,
}

/// A logical title: one or more series, possibly on several sources.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub title: String,
    pub members: Vec<SeriesRef>,
}

/// One chapter of one logical title, with every release of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Stable while the title's grouping doesn't change: `"{first member}#{chapter key}"`.
    pub key: String,
    pub group: usize,
    pub chapter_key: String,
    /// Best first (by the settings' source order, then newest).
    pub releases: Vec<Release>,
    pub read: bool,
    /// Newest release time.
    pub published: i64,
}

impl Entry {
    pub fn primary(&self) -> &Release {
        &self.releases[0]
    }

    /// `"Ch. 24.6"`, `"Vol. 2 Ch. 3"`, or `"Oneshot"`.
    pub fn chapter_label(&self) -> String {
        let r = self.primary();
        match (&r.volume, &r.chapter) {
            (_, Some(c)) if !c.is_empty() => format!("Ch. {c}"),
            (Some(v), _) if !v.is_empty() => format!("Vol. {v}"),
            _ => "Oneshot".into(),
        }
    }

    /// The first chapter title any release gives.
    pub fn chapter_title(&self) -> Option<&str> {
        self.releases.iter().find_map(|r| r.title.as_deref().filter(|t| !t.trim().is_empty()))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub groups: Vec<Group>,
    /// Newest first.
    pub entries: Vec<Entry>,
    pub group_of: HashMap<SeriesRef, usize>,
}

impl Feed {
    pub fn entry(&self, key: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.key == key)
    }

    pub fn unread(&self) -> usize {
        self.entries.iter().filter(|e| !e.read).count()
    }
}

fn read_key(series: &SeriesRef, chapter_key: &str) -> String {
    format!("{}#{chapter_key}", series.key())
}

impl Library {
    pub fn load(path: &Path) -> Library {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("mantracks: {} doesn't parse ({e}); starting empty", path.display());
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                Library::default()
            }),
            Err(_) => Library::default(),
        }
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("library serialises")
    }

    /// Adds or updates releases from one fetch. Read state from the source replaces what it said
    /// before; `personal` sticks once a release came from a personal feed.
    pub fn ingest(&mut self, releases: Vec<Release>, now: i64) {
        for mut r in releases {
            if let Some(old) = self.releases.get(&r.key()) {
                r.personal |= old.personal;
                // Sources that only give relative times ("1h ago") drift; keep the first.
                r.published = r.published.min(old.published);
                if r.read_at_source.is_none() {
                    r.read_at_source = old.read_at_source;
                }
            }
            self.releases.insert(r.key(), r);
        }
        let cutoff = now - RETENTION_DAYS * 86_400;
        self.releases.retain(|_, r| r.published >= cutoff);
        let mark_cutoff = now - 3 * 365 * 86_400;
        self.reads.retain(|_, m| m.at >= mark_cutoff);
    }

    /// Marks every listed entry read or unread across all of its title's series.
    pub fn mark(&mut self, feed: &Feed, entry_keys: &[&str], read: bool, now: i64) {
        for key in entry_keys {
            let Some(e) = feed.entry(key) else { continue };
            for m in &feed.groups[e.group].members {
                self.reads.insert(read_key(m, &e.chapter_key), ReadMark { read, at: now });
            }
        }
    }

    /// Manually merges the titles holding `a` and `b`.
    pub fn link(&mut self, a: SeriesRef, b: SeriesRef) {
        if a != b && !self.links.iter().any(|(x, y)| (x == &a && y == &b) || (x == &b && y == &a)) {
            self.links.push((a, b));
        }
    }

    /// Takes `s` out of its title: drops manual links that involve it and stops automatic
    /// merging for it.
    pub fn split(&mut self, s: &SeriesRef) {
        self.links.retain(|(x, y)| x != s && y != s);
        self.splits.insert(s.clone());
    }

    pub fn feed(&self) -> Feed {
        // Series and what's known about them, from their newest release.
        let mut series: BTreeMap<SeriesRef, &Release> = BTreeMap::new();
        for r in self.releases.values() {
            let e = series.entry(r.series_ref()).or_insert(r);
            if r.published > e.published {
                *e = r;
            }
        }
        let refs: Vec<SeriesRef> = series.keys().cloned().collect();
        let index: HashMap<&SeriesRef, usize> = refs.iter().enumerate().map(|(i, s)| (s, i)).collect();
        let mut uf = UnionFind::new(refs.len());

        let mut by_signal: HashMap<String, usize> = HashMap::new();
        for (i, s) in refs.iter().enumerate() {
            if self.splits.contains(s) {
                continue;
            }
            let r = series[s];
            let titles = std::iter::once(&r.series_title).chain(&r.alt_titles);
            let signals = titles
                .map(|t| normalize_title(t))
                .filter(|t| t.chars().count() >= MIN_MERGE_TITLE)
                .map(|t| format!("t:{t}"))
                .chain(r.links.iter().map(|l| format!("l:{l}")));
            for sig in signals {
                match by_signal.get(&sig) {
                    Some(&j) => uf.union(i, j),
                    None => {
                        by_signal.insert(sig, i);
                    }
                }
            }
        }
        for (a, b) in &self.links {
            if let (Some(&i), Some(&j)) = (index.get(a), index.get(b)) {
                uf.union(i, j);
            }
        }

        // Groups, numbered in series order; members best source first.
        let mut groups: Vec<Group> = Vec::new();
        let mut group_of: HashMap<SeriesRef, usize> = HashMap::new();
        let mut root_group: HashMap<usize, usize> = HashMap::new();
        for (i, s) in refs.iter().enumerate() {
            let g = *root_group.entry(uf.find(i)).or_insert_with(|| {
                groups.push(Group { title: String::new(), members: Vec::new() });
                groups.len() - 1
            });
            groups[g].members.push(s.clone());
            group_of.insert(s.clone(), g);
        }
        for g in &mut groups {
            g.members.sort_by_key(|m| (self.settings.rank(m.source), m.clone()));
            g.title = series[&g.members[0]].series_title.clone();
        }

        // Entries.
        let mut entries: BTreeMap<(usize, String), Vec<Release>> = BTreeMap::new();
        for r in self.releases.values() {
            let g = group_of[&r.series_ref()];
            entries.entry((g, r.chapter_key())).or_default().push(r.clone());
        }
        let mut out: Vec<Entry> = entries
            .into_iter()
            .map(|((g, chapter_key), mut releases)| {
                releases.sort_by_key(|r| (self.settings.rank(r.source), -r.published));
                let members = &groups[g].members;
                let mark = members
                    .iter()
                    .filter_map(|m| self.reads.get(&read_key(m, &chapter_key)))
                    .max_by_key(|m| m.at);
                let read = match mark {
                    Some(m) => m.read,
                    None => releases.iter().any(|r| r.read_at_source == Some(true)),
                };
                Entry {
                    key: format!("{}#{chapter_key}", members[0].key()),
                    group: g,
                    published: releases.iter().map(|r| r.published).max().unwrap_or(0),
                    chapter_key,
                    releases,
                    read,
                }
            })
            .collect();
        out.sort_by(|a, b| b.published.cmp(&a.published).then_with(|| a.key.cmp(&b.key)));
        Feed { groups, entries: out, group_of }
    }

    /// Entries of the same title with a lower chapter number than `entry`.
    pub fn earlier<'f>(feed: &'f Feed, entry: &Entry) -> Vec<&'f Entry> {
        let n = |e: &Entry| e.chapter_key.strip_prefix("ch:").and_then(|n| n.parse::<f64>().ok());
        let Some(this) = n(entry) else { return Vec::new() };
        feed.entries.iter().filter(|e| e.group == entry.group && n(e).is_some_and(|x| x < this)).collect()
    }
}

/// Writes `bytes` to `path` through a temporary file and a rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

struct UnionFind(Vec<usize>);

impl UnionFind {
    fn new(n: usize) -> Self {
        UnionFind((0..n).collect())
    }
    fn find(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            // Keep the lower index as root so grouping is deterministic.
            let (lo, hi) = if a < b { (a, b) } else { (b, a) };
            self.0[hi] = lo;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn rel(source: SourceId, series: &str, title: &str, ch: Option<&str>, published: i64) -> Release {
        Release {
            source,
            id: format!("{series}-{}", ch.unwrap_or("x")),
            series_id: series.into(),
            series_title: title.into(),
            alt_titles: vec![],
            chapter: ch.map(Into::into),
            volume: None,
            title: None,
            lang: Some("en".into()),
            group: None,
            url: format!("https://example.com/{series}/{}", ch.unwrap_or("x")),
            series_url: None,
            published,
            personal: false,
            read_at_source: None,
            links: vec![],
        }
    }

    const NOW: i64 = 1_800_000_000;

    fn lib(rs: Vec<Release>) -> Library {
        let mut l = Library::default();
        l.ingest(rs, NOW);
        l
    }

    #[test]
    fn same_title_and_chapter_on_two_sources_is_one_entry() {
        let l = lib(vec![
            rel(SourceId::Dynasty, "nettles", "Some Prefer Nettles", Some("11"), NOW - 100),
            rel(SourceId::MangaDex, "uuid-1", "Some Prefer Nettles!", Some("11.0"), NOW - 50),
            rel(SourceId::MangaDex, "uuid-1", "Some Prefer Nettles!", Some("10"), NOW - 5000),
        ]);
        let f = l.feed();
        assert_eq!(f.groups.len(), 1);
        assert_eq!(f.entries.len(), 2);
        let e = &f.entries[0];
        assert_eq!(e.releases.len(), 2);
        assert_eq!(e.primary().source, SourceId::MangaDex, "settings order puts MangaDex first");
        assert_eq!(e.published, NOW - 50);
    }

    #[test]
    fn alt_titles_and_cross_site_ids_merge() {
        let mut a = rel(SourceId::MangaDex, "m", "Tenken 4koma Gekijou", Some("34"), NOW);
        a.alt_titles = vec!["Tenken 4-koma Theater".into()];
        let b = rel(SourceId::Comix, "c", "Tenken 4-koma Theater", Some("34"), NOW);
        let mut c = rel(SourceId::Dynasty, "d", "Something Else Entirely", Some("34"), NOW);
        c.links = vec!["al:164246".into()];
        a.links = vec!["al:164246".into()];
        let f = lib(vec![a, b, c]).feed();
        assert_eq!(f.groups.len(), 1, "{:?}", f.groups);
        assert_eq!(f.entries.len(), 1);
    }

    #[test]
    fn reading_on_one_source_reads_the_merged_entry_and_later_releases_of_it() {
        let mut l = lib(vec![rel(SourceId::MangaDex, "m", "Title Here", Some("5"), NOW - 100)]);
        let f = l.feed();
        let key = f.entries[0].key.clone();
        l.mark(&f, &[&key], true, NOW);
        // Dynasty releases the same chapter later.
        l.ingest(vec![rel(SourceId::Dynasty, "d", "Title Here", Some("5"), NOW + 10)], NOW + 10);
        let f = l.feed();
        assert_eq!(f.entries.len(), 1);
        assert!(f.entries[0].read);
    }

    #[test]
    fn source_read_state_applies_unless_overridden() {
        let mut r = rel(SourceId::MangaDex, "m", "Title Here", Some("5"), NOW);
        r.read_at_source = Some(true);
        let mut l = lib(vec![r]);
        let f = l.feed();
        assert!(f.entries[0].read);
        let key = f.entries[0].key.clone();
        l.mark(&f, &[&key], false, NOW + 1);
        assert!(!l.feed().entries[0].read, "a manual mark wins");
    }

    #[test]
    fn split_and_link_override_automatic_merging() {
        let mut l = lib(vec![
            rel(SourceId::MangaDex, "m", "Same Name", Some("1"), NOW),
            rel(SourceId::Dynasty, "d", "Same Name", Some("1"), NOW),
            rel(SourceId::Comix, "c", "Different", Some("1"), NOW),
        ]);
        assert_eq!(l.feed().groups.len(), 2);
        l.split(&SeriesRef::new(SourceId::Dynasty, "d"));
        assert_eq!(l.feed().groups.len(), 3);
        l.link(SeriesRef::new(SourceId::Comix, "c"), SeriesRef::new(SourceId::MangaDex, "m"));
        let f = l.feed();
        assert_eq!(f.groups.len(), 2);
        let g = f.group_of[&SeriesRef::new(SourceId::Comix, "c")];
        assert_eq!(g, f.group_of[&SeriesRef::new(SourceId::MangaDex, "m")]);
        assert_eq!(f.groups[g].title, "Same Name", "MangaDex's title leads");
    }

    #[test]
    fn short_titles_and_oneshots_dont_merge() {
        let f = lib(vec![
            rel(SourceId::MangaDex, "m", "Ok", None, NOW),
            rel(SourceId::Dynasty, "d", "Ok", None, NOW),
        ])
        .feed();
        assert_eq!(f.groups.len(), 2);
        assert_eq!(f.entries.len(), 2);
    }

    #[test]
    fn old_releases_are_dropped_and_library_round_trips() {
        let mut l = lib(vec![
            rel(SourceId::MangaDex, "m", "Title Here", Some("5"), NOW),
            rel(SourceId::MangaDex, "m", "Title Here", Some("1"), NOW - (RETENTION_DAYS + 1) * 86_400),
        ]);
        assert_eq!(l.releases.len(), 1);
        l.split(&SeriesRef::new(SourceId::Dynasty, "x"));
        let back: Library = serde_json::from_slice(&l.to_json()).unwrap();
        assert_eq!(back, l);
    }

    #[test]
    fn earlier_chapters() {
        let f = lib(vec![
            rel(SourceId::MangaDex, "m", "Title Here", Some("1"), NOW - 3),
            rel(SourceId::MangaDex, "m", "Title Here", Some("2"), NOW - 2),
            rel(SourceId::MangaDex, "m", "Title Here", Some("10"), NOW - 1),
            rel(SourceId::MangaDex, "x", "Other Title", Some("1"), NOW),
        ])
        .feed();
        let ten = f.entries.iter().find(|e| e.chapter_key == "ch:10").unwrap();
        assert_eq!(Library::earlier(&f, ten).len(), 2);
    }
}
