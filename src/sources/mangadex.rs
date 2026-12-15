//! MangaDex, through its public API (api.mangadex.org).
//!
//! - Signed out: the newest chapters site-wide (`GET /chapter`).
//! - Signed in: the followed-manga feed (`GET /user/follows/manga/feed`) plus the account's read
//!   markers (`GET /manga/read`), and marking read/unread in the app is written back
//!   (`POST /manga/{id}/read`).
//!
//! Signing in uses a *personal API client* (MangaDex ▸ Settings ▸ API Clients): its client id and
//! secret plus the account's username and password, exchanged for a 15-minute access token with
//! the OAuth password grant and renewed with the refresh token.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use serde::Deserialize;

use super::{Account, AccountField, FetchCx, Fetched, Result, Source, SourceError, field};
use crate::model::{Release, SourceId, now_unix, parse_timestamp};

const API: &str = "https://api.mangadex.org";
const SITE: &str = "https://mangadex.org";
const TOKEN_URL: &str = "https://auth.mangadex.org/realms/mangadex/protocol/openid-connect/token";
const PAGE: usize = 100;

const FIELDS: &[AccountField] = &[
    AccountField { key: "client_id", label: "Client ID", secret: false },
    AccountField { key: "client_secret", label: "Client secret", secret: true },
    AccountField { key: "username", label: "Username", secret: false },
    AccountField { key: "password", label: "Password", secret: true },
];

#[derive(Default)]
pub struct MangaDex {
    session: Mutex<Option<Session>>,
}

struct Session {
    /// Which credentials it belongs to, so changing them in Settings signs in again.
    who: String,
    access: String,
    refresh: Option<String>,
    expires_at: i64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
}

impl MangaDex {
    /// A valid access token, signing in or refreshing as needed.
    fn token(&self, cx: &FetchCx, account: &Account) -> Result<String> {
        let (client_id, client_secret) = (field(account, "client_id")?, field(account, "client_secret")?);
        let (username, password) = (field(account, "username")?, field(account, "password")?);
        let who = format!("{client_id}\n{username}");
        let mut session = self.session.lock().unwrap();
        let now = now_unix();
        if let Some(s) = session.as_ref().filter(|s| s.who == who) {
            if s.expires_at > now + 30 {
                return Ok(s.access.clone());
            }
        }
        let refresh = session.as_ref().filter(|s| s.who == who).and_then(|s| s.refresh.clone());
        let grant = |form: Vec<(&str, &str)>| -> Result<TokenResponse> {
            let resp = cx.http.agent.post(TOKEN_URL).send_form(form)?;
            super::json(resp, "MangaDex sign-in").map_err(|e| SourceError::auth(e.message))
        };
        let tokens = match refresh.as_deref().map(|rt| {
            grant(vec![("grant_type", "refresh_token"), ("refresh_token", rt), ("client_id", client_id), ("client_secret", client_secret)])
        }) {
            Some(Ok(t)) => t,
            _ => grant(vec![
                ("grant_type", "password"),
                ("username", username),
                ("password", password),
                ("client_id", client_id),
                ("client_secret", client_secret),
            ])?,
        };
        let access = tokens.access_token.clone();
        *session = Some(Session {
            who,
            access: tokens.access_token,
            refresh: tokens.refresh_token.or(refresh),
            expires_at: now + tokens.expires_in.unwrap_or(900),
        });
        Ok(access)
    }

    fn chapters(&self, cx: &FetchCx, token: Option<&str>) -> Result<Vec<Chapter>> {
        let path = if token.is_some() { "/user/follows/manga/feed" } else { "/chapter" };
        let mut req = cx
            .http
            .agent
            .get(format!("{API}{path}"))
            .query("limit", PAGE.to_string())
            .query("order[readableAt]", "desc")
            .query("includes[]", "manga")
            .query("includes[]", "scanlation_group");
        for l in cx.langs {
            req = req.query("translatedLanguage[]", l);
        }
        let ratings: &[&str] = if token.is_some() {
            // Follows are the person's own choice: show every rating.
            &["safe", "suggestive", "erotica", "pornographic"]
        } else {
            &["safe", "suggestive", "erotica"]
        };
        for r in ratings {
            req = req.query("contentRating[]", *r);
        }
        if let Some(t) = token {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        let list: List<Chapter> = super::json(req.call()?, "MangaDex chapters")?;
        Ok(list.data)
    }

    /// Chapter ids read on the account, for these manga.
    fn read_markers(&self, cx: &FetchCx, token: &str, manga: &[&str]) -> Result<Vec<String>> {
        let mut read = Vec::new();
        for chunk in manga.chunks(100) {
            let mut req = cx.http.agent.get(format!("{API}/manga/read")).query("grouped", "true");
            for id in chunk {
                req = req.query("ids[]", *id);
            }
            let resp: ReadMarkers = super::json(req.header("Authorization", format!("Bearer {token}")).call()?, "MangaDex read markers")?;
            read.extend(resp.data.into_values().flatten());
        }
        Ok(read)
    }
}

impl Source for MangaDex {
    fn id(&self) -> SourceId {
        SourceId::MangaDex
    }

    fn homepage(&self) -> &'static str {
        SITE
    }

    fn account_fields(&self) -> &'static [AccountField] {
        FIELDS
    }

    fn account_help(&self) -> &'static str {
        "Create a personal API client in MangaDex ▸ Settings ▸ API Clients. Signed out, the feed shows MangaDex's newest chapters site-wide."
    }

    fn fetch(&self, cx: &FetchCx) -> Result<Fetched> {
        let Some(account) = cx.account.filter(|a| super::complete(Some(a), FIELDS)) else {
            let releases = to_releases(self.chapters(cx, None)?, false, &Default::default());
            return Ok(Fetched { releases, signed_in: false, note: None });
        };
        let token = self.token(cx, account)?;
        let chapters = self.chapters(cx, Some(&token))?;
        let mut manga: Vec<&str> = chapters.iter().filter_map(|c| c.manga()).map(|m| m.id.as_str()).collect();
        manga.sort_unstable();
        manga.dedup();
        // Read markers are a nicety: a failure there still shows the feed.
        let (read, note) = match self.read_markers(cx, &token, &manga) {
            Ok(ids) => (ids.into_iter().collect(), None),
            Err(e) => (Default::default(), Some(format!("read markers: {e}"))),
        };
        let releases = to_releases(chapters, true, &read);
        Ok(Fetched { releases, signed_in: true, note })
    }

    fn syncs_read(&self) -> bool {
        true
    }

    fn set_read(&self, cx: &FetchCx, releases: &[Release], read: bool) -> Result<()> {
        let Some(account) = cx.account.filter(|a| super::complete(Some(a), FIELDS)) else { return Ok(()) };
        let token = self.token(cx, account)?;
        let mut by_manga: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for r in releases.iter().filter(|r| r.source == SourceId::MangaDex) {
            by_manga.entry(&r.series_id).or_default().push(&r.id);
        }
        for (manga, ids) in by_manga {
            let body = if read {
                serde_json::json!({ "chapterIdsRead": ids, "chapterIdsUnread": [] })
            } else {
                serde_json::json!({ "chapterIdsRead": [], "chapterIdsUnread": ids })
            };
            let resp = cx
                .http
                .agent
                .post(format!("{API}/manga/{manga}/read"))
                .header("Authorization", format!("Bearer {token}"))
                .send_json(&body)?;
            let _: serde_json::Value = super::json(resp, "MangaDex mark read")?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct List<T> {
    data: Vec<T>,
}

#[derive(Deserialize)]
struct ReadMarkers {
    #[serde(default)]
    data: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
pub(crate) struct Chapter {
    id: String,
    attributes: ChapterAttrs,
    #[serde(default)]
    relationships: Vec<Relationship>,
}

#[derive(Deserialize)]
struct ChapterAttrs {
    #[serde(default)]
    volume: Option<String>,
    #[serde(default)]
    chapter: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default, rename = "translatedLanguage")]
    lang: Option<String>,
    #[serde(default, rename = "readableAt")]
    readable_at: Option<String>,
    #[serde(default, rename = "publishAt")]
    publish_at: Option<String>,
}

#[derive(Deserialize)]
struct Relationship {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    attributes: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct MangaAttrs {
    #[serde(default)]
    title: BTreeMap<String, String>,
    #[serde(default, rename = "altTitles")]
    alt_titles: Vec<BTreeMap<String, String>>,
    #[serde(default)]
    links: Option<BTreeMap<String, String>>,
}

impl Chapter {
    fn manga(&self) -> Option<&Relationship> {
        self.relationships.iter().find(|r| r.kind == "manga")
    }
}

/// A recorded `GET /chapter` response as public releases (demo data, tests).
pub fn parse_list(json: &str) -> Result<Vec<Release>> {
    let list: List<Chapter> = serde_json::from_str(json)?;
    Ok(to_releases(list.data, false, &Default::default()))
}

/// Picks the English title, else romanised Japanese/Korean/Chinese, else any.
fn best_title(titles: &BTreeMap<String, String>) -> Option<String> {
    ["en", "ja-ro", "ko-ro", "zh-ro"]
        .iter()
        .find_map(|k| titles.get(*k))
        .or_else(|| titles.values().next())
        .cloned()
}

pub(crate) fn to_releases(chapters: Vec<Chapter>, personal: bool, read: &std::collections::HashSet<String>) -> Vec<Release> {
    chapters
        .into_iter()
        .filter_map(|c| {
            let manga = c.manga()?;
            let manga_id = manga.id.clone();
            let attrs: MangaAttrs = serde_json::from_value(manga.attributes.clone()?).ok()?;
            let series_title = best_title(&attrs.title)?;
            let mut alt_titles: Vec<String> = attrs.title.values().chain(attrs.alt_titles.iter().flat_map(|m| m.values())).cloned().collect();
            alt_titles.retain(|t| *t != series_title);
            alt_titles.dedup();
            let links = attrs
                .links
                .unwrap_or_default()
                .into_iter()
                .filter(|(k, _)| matches!(k.as_str(), "al" | "mu" | "mal"))
                .map(|(k, v)| format!("{k}:{v}"))
                // Other sites (Comix) link to MangaDex titles by this id.
                .chain(std::iter::once(format!("md:{manga_id}")))
                .collect();
            let groups: Vec<String> = c
                .relationships
                .iter()
                .filter(|r| r.kind == "scanlation_group")
                .filter_map(|r| r.attributes.as_ref()?.get("name")?.as_str().map(String::from))
                .collect();
            let published = c.attributes.readable_at.as_deref().or(c.attributes.publish_at.as_deref()).and_then(parse_timestamp)?;
            Some(Release {
                source: SourceId::MangaDex,
                url: format!("{SITE}/chapter/{}", c.id),
                series_url: Some(format!("{SITE}/title/{manga_id}")),
                read_at_source: personal.then(|| read.contains(&c.id)),
                id: c.id,
                series_id: manga_id,
                series_title,
                alt_titles,
                chapter: c.attributes.chapter.filter(|s| !s.is_empty()),
                volume: c.attributes.volume.filter(|s| !s.is_empty()),
                title: c.attributes.title.filter(|s| !s.trim().is_empty()),
                lang: c.attributes.lang,
                group: (!groups.is_empty()).then(|| groups.join(", ")),
                published,
                personal,
                links,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAPTERS: &str = include_str!("fixtures/mangadex-chapters.json");

    #[test]
    fn parses_chapter_list_with_manga_and_groups() {
        let list: List<Chapter> = serde_json::from_str(CHAPTERS).unwrap();
        let n = list.data.len();
        let read = ["c2700aab-9f2f-4bb1-9878-f8ca9dfffa10".to_string()].into_iter().collect();
        let rs = to_releases(list.data, true, &read);
        assert_eq!(rs.len(), n);
        let r = rs.iter().find(|r| r.id == "c2700aab-9f2f-4bb1-9878-f8ca9dfffa10").unwrap();
        assert_eq!(r.series_title, "Tenken 4koma Gekijou ~Fran to Shishou no Nichijou~");
        assert_eq!(r.series_id, "983c0d0a-8cad-4b1b-b054-d1c0463527ac");
        assert_eq!(r.chapter.as_deref(), Some("34"));
        assert_eq!(r.volume.as_deref(), Some("2"));
        assert_eq!(r.url, "https://mangadex.org/chapter/c2700aab-9f2f-4bb1-9878-f8ca9dfffa10");
        assert!(r.links.contains(&"al:164246".to_string()), "{:?}", r.links);
        assert!(r.alt_titles.iter().any(|t| t == "Tenken 4-koma Theater ~Fran and Master's Daily Life~"));
        assert_eq!(r.read_at_source, Some(true));
        assert!(r.links.contains(&"md:983c0d0a-8cad-4b1b-b054-d1c0463527ac".to_string()));
        assert_eq!(rs.iter().filter(|r| r.read_at_source == Some(false)).count(), n - 1);
    }
}
