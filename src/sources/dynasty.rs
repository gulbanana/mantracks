//! Dynasty Reader (dynasty-scans.com): public "Recently Added" only.
//!
//! `/chapters/added.json` gives each chapter's series, tags and scanlators but no time;
//! the Atom feed `/feed?added=1` gives the same 25 chapters with publish times. Both are fetched
//! and joined on the chapter permalink.

use std::collections::HashMap;

use serde::Deserialize;

use super::{FetchCx, Fetched, Result, Source};
use crate::model::{Release, SourceId, chapter_from_text, now_unix, parse_timestamp};

const BASE: &str = "https://dynasty-scans.com";

pub struct Dynasty;

impl Source for Dynasty {
    fn id(&self) -> SourceId {
        SourceId::Dynasty
    }

    fn homepage(&self) -> &'static str {
        BASE
    }

    fn fetch(&self, cx: &FetchCx) -> Result<Fetched> {
        let added = super::text(cx.http.agent.get(format!("{BASE}/chapters/added.json")).call()?, "recently added")?;
        // The feed only adds times; without it, rows fall back to the fetch time.
        let feed = cx
            .http
            .agent
            .get(format!("{BASE}/feed?added=1"))
            .header("Accept", "application/atom+xml")
            .call()
            .ok()
            .and_then(|r| super::text(r, "feed").ok())
            .unwrap_or_default();
        let releases = parse(&added, &feed, now_unix())?;
        Ok(Fetched { releases, signed_in: false, note: None })
    }
}

#[derive(Deserialize)]
struct Added {
    chapters: Vec<Chapter>,
}

#[derive(Deserialize)]
struct Chapter {
    title: String,
    #[serde(default)]
    series: Option<String>,
    permalink: String,
    #[serde(default)]
    tags: Vec<Tag>,
}

#[derive(Deserialize)]
struct Tag {
    #[serde(rename = "type")]
    kind: String,
    name: String,
    permalink: String,
}

/// Joins `added.json` with the Atom feed's publish times. `now` stands in for missing times.
pub fn parse(added_json: &str, atom: &str, now: i64) -> Result<Vec<Release>> {
    let added: Added = serde_json::from_str(added_json)?;
    let times = atom_times(atom);
    Ok(added
        .chapters
        .into_iter()
        .map(|c| {
            let series_tag = c.tags.iter().find(|t| t.kind == "Series");
            let (series_id, series_title, series_url) = match series_tag {
                Some(t) => (t.permalink.clone(), t.name.clone(), Some(format!("{BASE}/series/{}", t.permalink))),
                // Oneshots and doujins: the chapter is its own series.
                None => (format!("chapter/{}", c.permalink), c.series.clone().unwrap_or_else(|| c.title.clone()), None),
            };
            // "Series ch24.6: Volume 3 Extras" → chapter "24.6", title "Volume 3 Extras".
            let rest = c.title.strip_prefix(series_title.as_str()).unwrap_or(&c.title);
            let chapter = series_tag.and_then(|_| chapter_from_text(rest));
            let title = rest.split_once(": ").map(|(_, t)| t.trim().to_string()).filter(|t| !t.is_empty());
            let groups: Vec<&str> = c.tags.iter().filter(|t| t.kind == "Scanlator").map(|t| t.name.as_str()).collect();
            Release {
                source: SourceId::Dynasty,
                published: times.get(c.permalink.as_str()).copied().unwrap_or(now),
                url: format!("{BASE}/chapters/{}", c.permalink),
                id: c.permalink,
                series_id,
                series_title,
                alt_titles: Vec::new(),
                chapter,
                volume: None,
                title: if series_tag.is_some() { title } else { None },
                lang: Some("en".into()),
                group: (!groups.is_empty()).then(|| groups.join(", ")),
                series_url,
                personal: false,
                read_at_source: None,
                links: Vec::new(),
            }
        })
        .collect())
}

/// Chapter permalink → published time, from the Atom feed.
fn atom_times(atom: &str) -> HashMap<&str, i64> {
    let between = |s: &'_ str, open: &str, close: &str| -> Option<(usize, usize)> {
        let a = s.find(open)? + open.len();
        let b = a + s[a..].find(close)?;
        Some((a, b))
    };
    atom.split("<entry>")
        .skip(1)
        .filter_map(|entry| {
            let (ua, ub) = between(entry, "<url>", "</url>")?;
            let permalink = entry[ua..ub].rsplit("/chapters/").next()?;
            let (pa, pb) = between(entry, "<published>", "</published>")?;
            Some((permalink, parse_timestamp(&entry[pa..pb])?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDED: &str = include_str!("fixtures/dynasty-added.json");
    const ATOM: &str = include_str!("fixtures/dynasty-feed.xml");

    #[test]
    fn parses_recently_added_with_feed_times() {
        let rs = parse(ADDED, ATOM, 0).unwrap();
        assert_eq!(rs.len(), 3);
        let r = &rs[0];
        assert_eq!(r.series_title, "Even the Introverted Gals Wanna Get Out There!");
        assert_eq!(r.series_id, "even_the_introverted_gals_wanna_get_out_there");
        assert_eq!(r.chapter.as_deref(), Some("24.6"));
        assert_eq!(r.title.as_deref(), Some("Volume 3 Extras"));
        assert_eq!(r.group.as_deref(), Some("Wonderdream Scans"));
        assert_eq!(r.url, "https://dynasty-scans.com/chapters/even_the_introverted_gals_wanna_get_out_there_ch24_6");
        assert_eq!(r.published, parse_timestamp("2026-12-14T23:17:19-05:00").unwrap());

        let doujin = &rs[2];
        assert_eq!(doujin.series_id, "chapter/a_doujin_oneshot");
        assert_eq!(doujin.chapter, None);
        assert_eq!(doujin.published, 0, "missing from the feed: falls back to now");
    }
}
