//! Source plugins: each site the app reads updates from implements [`Source`].
//!
//! A source can offer a public feed (recent updates anyone sees), a personal feed (updates for
//! the signed-in account's follows), or both, and optionally sync read state back to the site.
//! Credentials are never in the code or the repo: the person types them into Settings, they are
//! kept in the Keychain ([`crate::secrets`]) and handed to [`Source::fetch`] as an [`Account`].
//!
//! Every method blocks on the network and runs on a worker thread ([`crate::sync`]).

pub mod comix;
pub mod dynasty;
pub mod mangadex;

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use crate::model::{Release, SourceId};

/// What the person typed into a source's account fields, by [`AccountField::key`].
pub type Account = BTreeMap<String, String>;

/// One field of a source's sign-in form.
#[derive(Clone, Copy, Debug)]
pub struct AccountField {
    pub key: &'static str,
    pub label: &'static str,
    /// Masked in the form.
    pub secret: bool,
}

/// What a fetch hands a source.
pub struct FetchCx<'a> {
    pub http: &'a Http,
    /// `Some` when the person saved credentials for this source.
    pub account: Option<&'a Account>,
    /// Translation languages to keep (`"en"`); empty keeps all.
    pub langs: &'a [String],
}

impl FetchCx<'_> {
    pub fn wants_lang(&self, lang: Option<&str>) -> bool {
        match lang {
            _ if self.langs.is_empty() => true,
            None => true,
            Some(l) => self.langs.iter().any(|w| l.eq_ignore_ascii_case(w) || l.to_lowercase().starts_with(&format!("{}-", w.to_lowercase()))),
        }
    }
}

#[derive(Debug, Default)]
pub struct Fetched {
    pub releases: Vec<Release>,
    /// The personal feed was fetched (credentials worked).
    pub signed_in: bool,
    /// Something worth showing that isn't an error ("signed out: public feed only").
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceError {
    pub message: String,
    /// The site rejected the saved credentials.
    pub auth: bool,
}

impl SourceError {
    pub fn new(message: impl Into<String>) -> Self {
        SourceError { message: message.into(), auth: false }
    }
    pub fn auth(message: impl Into<String>) -> Self {
        SourceError { message: message.into(), auth: true }
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<ureq::Error> for SourceError {
    fn from(e: ureq::Error) -> Self {
        SourceError::new(format!("network: {e}"))
    }
}

impl From<serde_json::Error> for SourceError {
    fn from(e: serde_json::Error) -> Self {
        SourceError::new(format!("unexpected response: {e}"))
    }
}

pub type Result<T> = std::result::Result<T, SourceError>;

pub trait Source: Send + Sync {
    fn id(&self) -> SourceId;

    /// The site, for Settings.
    fn homepage(&self) -> &'static str;

    /// Sign-in fields; empty for a public-only source.
    fn account_fields(&self) -> &'static [AccountField] {
        &[]
    }

    /// A line for Settings about what the account needs ("create a personal API client at …").
    fn account_help(&self) -> &'static str {
        ""
    }

    /// Fetches recent releases: the personal feed when signed in, and/or the public one.
    fn fetch(&self, cx: &FetchCx) -> Result<Fetched>;

    /// Whether [`Source::set_read`] does anything.
    fn syncs_read(&self) -> bool {
        false
    }

    /// Marks releases read or unread on the site.
    fn set_read(&self, _cx: &FetchCx, _releases: &[Release], _read: bool) -> Result<()> {
        Ok(())
    }
}

/// Every built-in source, in Settings order.
pub fn all() -> Vec<Arc<dyn Source>> {
    vec![
        Arc::new(mangadex::MangaDex::default()),
        Arc::new(dynasty::Dynasty),
        Arc::new(comix::Comix),
    ]
}

pub const USER_AGENT: &str = concat!("Mantracks/", env!("CARGO_PKG_VERSION"), " (personal update tracker)");

/// A blocking HTTP client shared by every source: rustls with the `ring` backend (TLS 1.3, which
/// MangaDex requires and Apple's legacy Secure Transport lacks; `ring` cross-compiles for iOS
/// where aws-lc needs CMake), Mozilla's roots, gzip, a non-browser User-Agent (MangaDex blocks
/// spoofed browser ones), and 4xx/5xx returned as responses so sources can read error bodies.
pub struct Http {
    pub agent: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Http::new(USER_AGENT)
    }
}

impl Http {
    pub fn new(user_agent: &str) -> Self {
        use ureq::tls::{TlsConfig, TlsProvider};
        // ureq uses the process-wide default provider; Err means one is already installed.
        // (Deprecated only for lacking post-quantum key exchange, which aws-lc-rs has.)
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent = ureq::Agent::config_builder()
            .tls_config(TlsConfig::builder().provider(TlsProvider::Rustls).build())
            .timeout_global(Some(Duration::from_secs(30)))
            .user_agent(user_agent)
            .http_status_as_error(false)
            .build()
            .new_agent();
        Http { agent }
    }
}

/// Checks a response's status and reads it as JSON, keeping a little of an error body.
pub fn json<T: serde::de::DeserializeOwned>(mut resp: ureq::http::Response<ureq::Body>, what: &str) -> Result<T> {
    let status = resp.status();
    if !status.is_success() {
        let body = resp.body_mut().read_to_string().unwrap_or_default();
        let snippet: String = body.chars().take(200).collect();
        let msg = format!("{what}: HTTP {} {snippet}", status.as_u16());
        return Err(if status.as_u16() == 401 || status.as_u16() == 403 { SourceError::auth(msg) } else { SourceError::new(msg) });
    }
    Ok(resp.body_mut().read_json()?)
}

/// Checks a response's status and reads it as text.
pub fn text(mut resp: ureq::http::Response<ureq::Body>, what: &str) -> Result<String> {
    let status = resp.status();
    let body = resp.body_mut().read_to_string()?;
    if !status.is_success() {
        let snippet: String = body.chars().take(200).collect();
        return Err(SourceError::new(format!("{what}: HTTP {} {snippet}", status.as_u16())));
    }
    Ok(body)
}

/// Reads a required account field.
pub fn field<'a>(account: &'a Account, key: &str) -> Result<&'a str> {
    account
        .get(key)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| SourceError::auth(format!("missing {key}")))
}

/// Whether every field of `fields` has a value.
pub fn complete(account: Option<&Account>, fields: &[AccountField]) -> bool {
    account.is_some_and(|a| fields.iter().all(|f| a.get(f.key).is_some_and(|v| !v.trim().is_empty())))
}
