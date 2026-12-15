//! Comix (comix.li, with the same backend on comix.st and comix.ws; comix.name lists the live
//! domains).
//!
//! - **Public:** the homepage server-renders its "Latest Updates" list as JSON in
//!   `<script id="initial-data">`. It's series-level: each item has the latest chapter number and
//!   a relative time ("56m ago") but no chapter id or group, so a release links to the series
//!   page. Items carry AniList / MAL / MangaUpdates / MangaDex ids, which merge them with the
//!   other sources reliably.
//! - **Personal (experimental, unverified):** Comix signs in through a Cloudflare Turnstile
//!   captcha, so the app can't sign in itself. Instead the person pastes the `Cookie` header of a
//!   signed-in browser session; the app then asks `/api/v1/user/following-feed`. The site's
//!   chapter APIs require a request signature computed by obfuscated JavaScript, which this app
//!   doesn't attempt; if the following feed turns out to need it too, the fetch says so and
//!   falls back to the public list.

use serde::Deserialize;

use super::{AccountField, FetchCx, Fetched, Result, Source, SourceError};
use crate::model::{Release, SourceId, now_unix};

const DEFAULT_HOST: &str = "comix.li";

const FIELDS: &[AccountField] = &[
    AccountField { key: "cookie", label: "Browser cookies", secret: true },
    AccountField { key: "host", label: "Domain (comix.li)", secret: false },
];

#[derive(Default)]
pub struct Comix;

impl Comix {
    fn host(cx: &FetchCx) -> String {
        cx.account
            .and_then(|a| a.get("host"))
            .map(|h| h.trim().trim_start_matches("https://").trim_end_matches('/').to_string())
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| DEFAULT_HOST.to_string())
    }

    fn public(&self, cx: &FetchCx, host: &str) -> Result<Vec<Release>> {
        let html = super::text(cx.http.agent.get(format!("https://{host}/")).call()?, "Comix home")?;
        parse_home(&html, host, now_unix())
    }

    fn personal(&self, cx: &FetchCx, host: &str, cookie: &str) -> Result<Vec<Release>> {
        let resp = cx
            .http
            .agent
            .get(format!("https://{host}/api/v1/user/following-feed"))
            .query("scope", "titles")
            .query("page", "1")
            .query("limit", "50")
            .header("Accept", "application/json")
            .header("X-Requested-With", "XMLHttpRequest")
            .header("Referer", format!("https://{host}/"))
            .header("Cookie", cookie)
            .call()?;
        let status = resp.status().as_u16();
        let body = super::text(resp, "Comix following feed").map_err(|e| match status {
            401 => SourceError::auth("Comix: the session cookie is signed out or expired"),
            403 if e.message.contains("token") => SourceError::new("Comix's following feed needs a signed request this app can't make"),
            _ => e,
        })?;
        parse_following(&body, host, now_unix())
    }
}

impl Source for Comix {
    fn id(&self) -> SourceId {
        SourceId::Comix
    }

    fn homepage(&self) -> &'static str {
        "https://comix.li"
    }

    fn account_fields(&self) -> &'static [AccountField] {
        FIELDS
    }

    fn account_help(&self) -> &'static str {
        "Experimental. Comix signs in with a captcha, so paste the Cookie header from a signed-in browser. Signed out, the feed shows Comix's latest updates."
    }

    fn fetch(&self, cx: &FetchCx) -> Result<Fetched> {
        let host = Self::host(cx);
        let cookie = cx.account.and_then(|a| a.get("cookie")).map(|c| c.trim()).filter(|c| !c.is_empty());
        if let Some(cookie) = cookie {
            match self.personal(cx, &host, cookie) {
                Ok(releases) => return Ok(Fetched { releases, signed_in: true, note: None }),
                Err(e) => {
                    let releases = self.public(cx, &host)?;
                    return Ok(Fetched { releases, signed_in: false, note: Some(format!("{e}; showing public updates")) });
                }
            }
        }
        Ok(Fetched { releases: self.public(cx, &host)?, signed_in: false, note: None })
    }
}

#[derive(Deserialize)]
struct InitialData {
    queries: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct Page<T> {
    items: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manga {
    hid: String,
    title: String,
    #[serde(default)]
    alt_titles: Vec<String>,
    #[serde(default)]
    latest_chapter: Option<f64>,
    #[serde(default)]
    latest_volume: Option<f64>,
    #[serde(default)]
    chapter_updated_at_formatted: Option<String>,
    #[serde(default)]
    links: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default)]
    url: Option<String>,
}

/// The "Latest Updates" list from the homepage's embedded JSON.
pub fn parse_home(html: &str, host: &str, now: i64) -> Result<Vec<Release>> {
    let marker = html.find("id=\"initial-data\"").ok_or_else(|| SourceError::new("Comix home: no initial-data (layout changed?)"))?;
    let start = marker + html[marker..].find('>').ok_or_else(|| SourceError::new("Comix home: bad initial-data"))? + 1;
    let end = start + html[start..].find("</script>").ok_or_else(|| SourceError::new("Comix home: bad initial-data"))?;
    let data: InitialData = serde_json::from_str(&html[start..end])?;
    let list = data
        .queries
        .iter()
        .find(|(k, _)| k.contains("\"list\"") && k.contains("chapter_updated_at"))
        .map(|(_, v)| v.clone())
        .ok_or_else(|| SourceError::new("Comix home: no latest-updates list (layout changed?)"))?;
    let page: Page<Manga> = serde_json::from_value(list)?;
    Ok(page.items.into_iter().filter_map(|m| manga_release(m, host, now)).collect())
}

fn manga_release(m: Manga, host: &str, now: i64) -> Option<Release> {
    let chapter = m.latest_chapter.filter(|&c| c > 0.0).map(fmt_number)?;
    let ago = m.chapter_updated_at_formatted.as_deref().and_then(parse_ago).unwrap_or(0);
    let series_url = format!("https://{host}{}", m.url.as_deref().unwrap_or(&format!("/title/{}", m.hid)));
    Some(Release {
        source: SourceId::Comix,
        id: format!("{}:{chapter}", m.hid),
        series_id: m.hid,
        series_title: m.title,
        alt_titles: m.alt_titles,
        chapter: Some(chapter),
        volume: m.latest_volume.filter(|&v| v > 0.0).map(fmt_number),
        title: None,
        lang: Some("en".into()),
        group: None,
        url: series_url.clone(),
        series_url: Some(series_url),
        // Relative times drift between fetches; the library keeps the earliest it saw.
        published: now - ago,
        personal: false,
        read_at_source: None,
        links: m.links.map(|l| cross_ids(&l)).unwrap_or_default(),
    })
}

#[derive(Deserialize)]
struct Envelope<T> {
    result: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedChapter {
    id: serde_json::Value,
    #[serde(default)]
    number: Option<f64>,
    #[serde(default)]
    volume: Option<f64>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    created_at_formatted: Option<String>,
    manga: FeedManga,
    #[serde(default)]
    group: Option<FeedGroup>,
}

#[derive(Deserialize)]
struct FeedManga {
    hid: String,
    title: String,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
struct FeedGroup {
    name: String,
}

/// The signed-in following feed (shape derived from the site's JS; unverified).
pub fn parse_following(body: &str, host: &str, now: i64) -> Result<Vec<Release>> {
    let env: Envelope<Page<FeedChapter>> = serde_json::from_str(body)?;
    Ok(env
        .result
        .items
        .into_iter()
        .map(|c| {
            let series_url = format!("https://{host}{}", c.manga.url.as_deref().unwrap_or(&format!("/title/{}", c.manga.hid)));
            let id = match &c.id {
                serde_json::Value::String(s) => s.clone(),
                v => v.to_string(),
            };
            Release {
                source: SourceId::Comix,
                url: c.url.as_deref().map(|u| format!("https://{host}{u}")).unwrap_or_else(|| series_url.clone()),
                id,
                series_id: c.manga.hid,
                series_title: c.manga.title,
                alt_titles: Vec::new(),
                chapter: c.number.map(fmt_number),
                volume: c.volume.filter(|&v| v > 0.0).map(fmt_number),
                title: c.name.filter(|n| !n.trim().is_empty()),
                lang: Some("en".into()),
                group: c.group.map(|g| g.name),
                series_url: Some(series_url),
                published: now - c.created_at_formatted.as_deref().and_then(parse_ago).unwrap_or(0),
                personal: true,
                read_at_source: None,
                links: Vec::new(),
            }
        })
        .collect())
}

/// `40.1` → `"40.1"`, `35.0` → `"35"`.
fn fmt_number(n: f64) -> String {
    if n.fract() == 0.0 { format!("{}", n as i64) } else { format!("{n}") }
}

/// `"56m ago"`, `"1h ago"`, `"3d ago"`, `"6mos ago"`, `"1yr ago"` → seconds.
pub fn parse_ago(s: &str) -> Option<i64> {
    let s = s.trim().trim_end_matches("ago").trim();
    let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let n: i64 = s[..digits].parse().ok()?;
    let unit = s[digits..].trim();
    let secs = match unit {
        "s" | "sec" | "secs" => 1,
        "m" | "min" | "mins" => 60,
        "h" | "hr" | "hrs" => 3600,
        "d" | "day" | "days" => 86_400,
        "w" | "wk" | "wks" => 604_800,
        "mo" | "mos" => 2_592_000,
        "y" | "yr" | "yrs" => 31_536_000,
        _ => return None,
    };
    Some(n * secs)
}

/// Comix's `links` (URLs) → the library's cross-site ids: `"al:193817"`, `"mal:182546"`,
/// `"mu:5cfe1st"`, `"md:<uuid>"`.
fn cross_ids(links: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    ["al", "mal", "mu", "md"]
        .iter()
        .filter_map(|k| {
            let url = links.get(*k)?.as_str()?;
            let id = url.trim_end_matches('/').rsplit('/').next()?;
            (!id.is_empty()).then(|| format!("{k}:{id}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = include_str!("fixtures/comix-home.html");

    #[test]
    fn parses_latest_updates_from_the_homepage() {
        let now = 1_800_000_000;
        let rs = parse_home(HOME, "comix.li", now).unwrap();
        assert_eq!(rs.len(), 3);
        let r = &rs[0];
        assert_eq!(r.series_id, "zk30");
        assert_eq!(r.chapter.as_deref(), Some("13.2"));
        assert_eq!(r.published, now - 56 * 60);
        assert!(r.url.starts_with("https://comix.li/title/zk30-"));
        assert!(r.links.contains(&"md:ed858324-c972-4d85-be4e-3287767eb7da".to_string()), "{:?}", r.links);
        assert!(r.links.contains(&"al:193817".to_string()));
        assert_eq!(rs[2].chapter.as_deref(), Some("35"));
    }

    #[test]
    fn parses_relative_times() {
        assert_eq!(parse_ago("56m ago"), Some(3360));
        assert_eq!(parse_ago("1h ago"), Some(3600));
        assert_eq!(parse_ago("6mos ago"), Some(6 * 2_592_000));
        assert_eq!(parse_ago("1yr ago"), Some(31_536_000));
        assert_eq!(parse_ago("just now"), None);
    }

    #[test]
    fn parses_the_following_feed_shape() {
        let body = r#"{"status":"ok","result":{"items":[{"id":12023126,"number":40.1,"volume":0,"isVolumeRelease":false,
            "name":"","url":"/title/l2n87-sister/12023126-chapter-40.1","createdAtFormatted":"1h ago",
            "manga":{"id":117292,"hid":"l2n87","title":"Sister-in-law","url":"/title/l2n87-sister"},
            "group":{"id":1,"name":"Some Group","url":"/groups/1"}}],"meta":{}}}"#;
        let rs = parse_following(body, "comix.li", 10_000).unwrap();
        assert_eq!(rs[0].id, "12023126");
        assert_eq!(rs[0].url, "https://comix.li/title/l2n87-sister/12023126-chapter-40.1");
        assert_eq!(rs[0].chapter.as_deref(), Some("40.1"));
        assert_eq!(rs[0].group.as_deref(), Some("Some Group"));
        assert!(rs[0].personal);
    }
}
