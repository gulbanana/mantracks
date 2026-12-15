//! The data every source produces and the rest of the app consumes.
//!
//! A [`Release`] is one chapter as one source lists it. The library merges releases of the same
//! logical title (across sources and across a source's own duplicate series) and the same chapter
//! number into one feed entry, so reading it anywhere reads it everywhere.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Which plugin a release came from. Stable strings: they are persisted and used in keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceId {
    MangaDex,
    Dynasty,
    Comix,
}

impl SourceId {
    pub const ALL: [SourceId; 3] = [SourceId::MangaDex, SourceId::Dynasty, SourceId::Comix];

    pub fn as_str(self) -> &'static str {
        match self {
            SourceId::MangaDex => "mangadex",
            SourceId::Dynasty => "dynasty",
            SourceId::Comix => "comix",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SourceId::MangaDex => "MangaDex",
            SourceId::Dynasty => "Dynasty",
            SourceId::Comix => "Comix",
        }
    }

    /// Two-letter badge shown on feed rows.
    pub fn short(self) -> &'static str {
        match self {
            SourceId::MangaDex => "MD",
            SourceId::Dynasty => "DY",
            SourceId::Comix => "CX",
        }
    }

    pub fn parse(s: &str) -> Option<SourceId> {
        SourceId::ALL.into_iter().find(|id| id.as_str() == s)
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A series as one source knows it: `(source, that source's series id)`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SeriesRef {
    pub source: SourceId,
    pub id: String,
}

impl SeriesRef {
    pub fn new(source: SourceId, id: impl Into<String>) -> Self {
        SeriesRef { source, id: id.into() }
    }

    /// `"mangadex:1234-…"`, used as a map key in the persisted library.
    pub fn key(&self) -> String {
        format!("{}:{}", self.source, self.id)
    }
}

/// One chapter as listed by one source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub source: SourceId,
    /// The source's chapter id, unique within the source.
    pub id: String,
    pub series_id: String,
    pub series_title: String,
    /// Other names the source gives the series; used to merge titles across sources.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alt_titles: Vec<String>,
    /// Chapter number as the source writes it (`"24.6"`); `None` for oneshots and extras.
    #[serde(default)]
    pub chapter: Option<String>,
    #[serde(default)]
    pub volume: Option<String>,
    /// The chapter's own title, if it has one.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    /// Where to read it.
    pub url: String,
    #[serde(default)]
    pub series_url: Option<String>,
    /// When the source published it, unix seconds.
    pub published: i64,
    /// Came from the signed-in account's personal feed rather than the public one.
    #[serde(default)]
    pub personal: bool,
    /// What the source says about read state: `Some(true)` read there, `Some(false)` unread
    /// there, `None` the source doesn't track it (or we're signed out).
    #[serde(default)]
    pub read_at_source: Option<bool>,
    /// Cross-site ids for the series (`"al:164246"`, `"mu:…"`, `"mal:…"`), the strongest merge
    /// signal when two sources both give one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
}

impl Release {
    pub fn series_ref(&self) -> SeriesRef {
        SeriesRef::new(self.source, self.series_id.clone())
    }

    /// `"dynasty:some_chapter"`: the release's identity in the library.
    pub fn key(&self) -> String {
        format!("{}:{}", self.source, self.id)
    }

    /// The chapter this release is, for merging: a normalised number, or the release itself when
    /// it has none (a oneshot only merges with itself).
    pub fn chapter_key(&self) -> String {
        match self.chapter.as_deref().and_then(normalize_chapter) {
            Some(n) => format!("ch:{n}"),
            None => format!("id:{}", self.key()),
        }
    }
}

/// `"024"` → `"24"`, `"24.50"` → `"24.5"`, `"1.0"` → `"1"`, `" 7 "` → `"7"`. Anything that isn't
/// a plain decimal number is lower-cased and kept, so `"7a"` still matches `"7A"`.
pub fn normalize_chapter(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if !int.is_empty() && int.bytes().all(|b| b.is_ascii_digit()) && frac.bytes().all(|b| b.is_ascii_digit()) {
        let int = int.trim_start_matches('0');
        let int = if int.is_empty() { "0" } else { int };
        let frac = frac.trim_end_matches('0');
        return Some(if frac.is_empty() { int.to_string() } else { format!("{int}.{frac}") });
    }
    Some(s.to_lowercase())
}

/// Finds a chapter number in free text: `"Series ch24.6: Extras"` → `"24.6"`,
/// `"Chapter 12"` → `"12"`. Returns the first match after a `ch`/`chapter` marker.
pub fn chapter_from_text(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while let Some(pos) = lower[i..].find("ch") {
        let start = i + pos;
        // Must start a word: "ch12" yes, "march 3" no.
        let word_start = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let mut j = start + 2;
        for suffix in ["apter", "."] {
            if lower[j..].starts_with(suffix) {
                j += suffix.len();
            }
        }
        while j < bytes.len() && bytes[j] == b' ' {
            j += 1;
        }
        let num_start = j;
        while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
            j += 1;
        }
        let num = lower[num_start..j].trim_end_matches('.');
        if word_start && !num.is_empty() && num.as_bytes()[0].is_ascii_digit() {
            return Some(num.to_string());
        }
        i = start + 2;
    }
    None
}

/// A title reduced for matching: lower case, letters and digits only, single spaces.
/// `"Even the Introverted Gals Wanna Get Out There!"` → `"even the introverted gals wanna get out there"`.
pub fn normalize_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut space = false;
    for c in title.chars() {
        if c.is_alphanumeric() {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.extend(c.to_lowercase());
        } else if c == '\'' || c == '’' {
            // "Can't" and "Cant" match.
        } else {
            space = true;
        }
    }
    out
}

/// Parses RFC 3339 / ISO 8601 timestamps (`2026-12-14T22:47:26-05:00`, `…Z`, `…+00:00`,
/// fractional seconds) to unix seconds.
pub fn parse_timestamp(s: &str) -> Option<i64> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut rest = &s[19..];
    if let Some(r) = rest.strip_prefix('.') {
        rest = r.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let r = &rest[1..];
            let (oh, om) = match r.split_once(':') {
                Some((a, b)) => (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?),
                None if r.len() == 4 => (r[..2].parse().ok()?, r[2..].parse().ok()?),
                None => (r.parse().ok()?, 0),
            };
            sign * (oh * 3600 + om * 60)
        }
    };
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + sec - offset)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `"now"`, `"5m"`, `"3h"`, `"2d"`, `"6w"`: compact age for feed rows.
pub fn age(now: i64, then: i64) -> String {
    let s = (now - then).max(0);
    match s {
        0..60 => "now".into(),
        60..3600 => format!("{}m", s / 60),
        3600..86_400 => format!("{}h", s / 3600),
        86_400..1_209_600 => format!("{}d", s / 86_400),
        _ => format!("{}w", s / 604_800),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_numbers_normalise() {
        assert_eq!(normalize_chapter("024").as_deref(), Some("24"));
        assert_eq!(normalize_chapter("24.50").as_deref(), Some("24.5"));
        assert_eq!(normalize_chapter("1.0").as_deref(), Some("1"));
        assert_eq!(normalize_chapter("0").as_deref(), Some("0"));
        assert_eq!(normalize_chapter("7A").as_deref(), Some("7a"));
        assert_eq!(normalize_chapter("  "), None);
    }

    #[test]
    fn chapter_numbers_come_out_of_titles() {
        let t = "Even the Introverted Gals Wanna Get Out There! ch24.6: Volume 3 Extras";
        assert_eq!(chapter_from_text(t).as_deref(), Some("24.6"));
        assert_eq!(chapter_from_text("Some Prefer Nettles ch11: That's so unfair.").as_deref(), Some("11"));
        assert_eq!(chapter_from_text("Chapter 12").as_deref(), Some("12"));
        assert_eq!(chapter_from_text("Ch. 3").as_deref(), Some("3"));
        assert_eq!(chapter_from_text("A March Story"), None);
        assert_eq!(chapter_from_text("Oneshot"), None);
    }

    #[test]
    fn titles_normalise() {
        assert_eq!(normalize_title("Even the Introverted Gals Wanna Get Out There!"), "even the introverted gals wanna get out there");
        assert_eq!(normalize_title("Can’t Stop -- Won't  Stop"), "cant stop wont stop");
        assert_eq!(normalize_title("転剣4コマ劇場"), "転剣4コマ劇場");
    }

    #[test]
    fn timestamps_parse() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_timestamp("2026-12-15T09:56:36+00:00"), Some(1_797_328_596));
        assert_eq!(parse_timestamp("2026-12-15T04:56:36-05:00"), Some(1_797_328_596));
        assert_eq!(parse_timestamp("2026-12-15T09:56:36.123Z"), Some(1_797_328_596));
        assert_eq!(parse_timestamp("garbage"), None);
    }
}
