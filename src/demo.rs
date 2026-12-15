//! Sample data and named scenes for `--snap` and tests, built from the recorded source responses
//! in `src/sources/fixtures` with times moved to just before now. Never touches the network or
//! the saved library.

use crate::library::Library;
use crate::model::{SourceId, now_unix};
use crate::sources::{comix, dynasty, mangadex};
use crate::{Sheet, State};

const DYNASTY_ADDED: &str = include_str!("sources/fixtures/dynasty-added.json");
const DYNASTY_FEED: &str = include_str!("sources/fixtures/dynasty-feed.xml");
const MANGADEX: &str = include_str!("sources/fixtures/mangadex-chapters.json");
const COMIX: &str = include_str!("sources/fixtures/comix-home.html");

pub const SCENES: &[(&str, fn(&mut State))] = &[
    ("demo", |s| *s = demo_state()),
    ("all", |s| {
        *s = demo_state();
        s.library.settings.unread_only = false;
        s.rebuild();
    }),
    ("detail", |s| {
        *s = demo_state();
        let key = s.feed.entries.iter().find(|e| e.releases.len() > 1).unwrap_or(&s.feed.entries[0]).key.clone();
        s.sheet = Some(Sheet::Entry(key));
    }),
    ("settings", |s| {
        *s = demo_state();
        // Real plugins for their forms; a scene never fetches, and headless runs get Rune's
        // in-memory Keychain.
        s.net = crate::sync::Net::new(crate::sources::all(), None);
        s.status.insert(SourceId::Dynasty, crate::SourceStatus::Ok { count: 25, signed_in: false, note: None });
        s.status.insert(SourceId::Comix, crate::SourceStatus::Failed("Comix home: HTTP 503".into()));
        s.open_settings();
        if let Some(form) = &mut s.form {
            form.loaded = SourceId::ALL.to_vec();
        }
    }),
    ("merging", |s| {
        *s = demo_state();
        let key = s.feed.entries[1].key.clone();
        s.start_merge(&key);
    }),
];

/// A library of every fixture, newest release `now - 4 min`, with one chapter also "on" Dynasty
/// so a merged entry shows, and one entry read.
pub fn library(now: i64) -> Library {
    let mut rs = Vec::new();
    rs.extend(dynasty::parse(DYNASTY_ADDED, DYNASTY_FEED, 0).unwrap_or_default());
    rs.extend(mangadex::parse_list(MANGADEX).unwrap_or_default());
    rs.extend(comix::parse_home(COMIX, "comix.li", 0).unwrap_or_default());
    // Fixture times are absolute (or relative to 0): line them up just before `now`, keeping order.
    let newest = rs.iter().filter(|r| r.published > 1_000_000_000).map(|r| r.published).max().unwrap_or(0);
    for (i, r) in rs.iter_mut().enumerate() {
        r.published = if r.published > 1_000_000_000 { now - 240 - (newest - r.published) } else { now - 240 + r.published - (i as i64) * 7_200 };
    }
    // The same MangaDex chapter, also out on Dynasty: one merged row.
    if let Some(md) = rs.iter().find(|r| r.source == SourceId::MangaDex).cloned() {
        let mut dy = md.clone();
        dy.source = SourceId::Dynasty;
        dy.id = "demo_dynasty_copy".into();
        dy.series_id = "demo_series".into();
        dy.url = "https://dynasty-scans.com/chapters/demo".into();
        dy.group = Some("Another Group".into());
        dy.links.clear();
        dy.published -= 3_600;
        rs.push(dy);
    }
    let mut lib = Library::default();
    lib.ingest(rs, now);
    let feed = lib.feed();
    if let Some(e) = feed.entries.get(3) {
        let key = e.key.clone();
        lib.mark(&feed, &[&key], true, now);
    }
    lib
}

pub fn demo_state() -> State {
    State::new(library(now_unix()), crate::sync::Net::offline())
}
