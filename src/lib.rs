//! Mantracks: a manga update tracker. One Rust crate is the whole app.
//!
//! - [`sources`]: one plugin per site (MangaDex, Dynasty, Comix) turning its updates into
//!   [`model::Release`]s, with optional sign-in kept in the Keychain ([`secrets`]).
//! - [`library`]: every release seen, merged into logical titles and chapters across sources,
//!   with read marks and manual merge/split overrides; saved as JSON in Application Support.
//! - [`sync`]: worker threads for network, Keychain and disk; results wake the UI.
//! - [`view`] and [`ui`]: the single-page feed and its sheets.
//!
//! On iOS, the Xcode project in `ios/` links this crate as a static library and its C `main`
//! calls [`mantracks_main`]. On the Mac, `cargo run` opens the same UI in a window, and
//! `cargo run -- fetch [source]` prints what the sources return (no UI).

pub mod demo;
pub mod library;
pub mod model;
pub mod secrets;
pub mod sources;
pub mod sync;
pub mod ui;
pub mod view;

use std::collections::BTreeMap;
use std::path::PathBuf;

use rune::{App, AppSpec, TextEdit, Tx};

use library::{Feed, Library};
use model::{Release, SeriesRef, SourceId, now_unix};
use sources::Account;
use sync::{Msg, Net};

/// iPhone 16 / 17 logical size in points, the default for desktop preview and `--snap`.
pub const PHONE_SIZE: (f32, f32) = (393.0, 852.0);
pub const APP_ID: &str = "com.agilepc.mantracks";
/// Coming back to the app refreshes when the last fetch is older than this.
const STALE_SECS: i64 = 5 * 60;

#[derive(Clone, Debug, PartialEq)]
pub enum SourceStatus {
    Idle,
    Loading,
    Ok { count: usize, signed_in: bool, note: Option<String> },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Sheet {
    /// A feed entry's details, by entry key.
    Entry(String),
    Settings,
}

/// The Settings form: account fields per source and the language list.
pub struct Form {
    pub fields: BTreeMap<(SourceId, &'static str), TextEdit>,
    pub langs: TextEdit,
    /// Sources whose saved account has been read from the Keychain into `fields`.
    pub loaded: Vec<SourceId>,
    pub message: Option<String>,
}

pub struct State {
    pub library: Library,
    /// Derived from `library`; rebuilt after every change.
    pub feed: Feed,
    /// Indices into `feed.entries` that the list shows (after the unread filter).
    pub visible: Vec<usize>,
    pub status: BTreeMap<SourceId, SourceStatus>,
    pub sheet: Option<Sheet>,
    /// Picking a second title to merge with this series (and its display title).
    pub merging: Option<(SeriesRef, String)>,
    pub form: Option<Form>,
    pub net: Net,
}

impl Default for State {
    /// Empty, offline and in memory: for tests and scenes.
    fn default() -> Self {
        State::new(Library::default(), Net::offline())
    }
}

impl State {
    pub fn new(library: Library, net: Net) -> Self {
        let mut s = State {
            library,
            feed: Feed::default(),
            visible: Vec::new(),
            status: BTreeMap::new(),
            sheet: None,
            merging: None,
            form: None,
            net,
        };
        s.rebuild();
        s
    }

    /// The real app: the library from Application Support and every source.
    pub fn load() -> Self {
        let path = library_path();
        let library = path.as_deref().map(Library::load).unwrap_or_default();
        State::new(library, Net::new(sources::all(), path))
    }

    pub fn rebuild(&mut self) {
        self.feed = self.library.feed();
        let unread_only = self.library.settings.unread_only;
        self.visible = (0..self.feed.entries.len()).filter(|&i| !unread_only || !self.feed.entries[i].read).collect();
        if let Some(Sheet::Entry(key)) = &self.sheet {
            if self.feed.entry(key).is_none() {
                self.sheet = None;
            }
        }
    }

    fn changed(&mut self) {
        self.rebuild();
        let bytes = self.library.to_json();
        self.net.write(bytes);
    }

    pub fn refreshing(&self) -> bool {
        self.status.values().any(|s| *s == SourceStatus::Loading)
    }

    pub fn refresh(&mut self) {
        if self.refreshing() {
            return;
        }
        let which: Vec<SourceId> = self.net.sources.iter().map(|s| s.id()).filter(|&id| self.library.settings.enabled(id)).collect();
        for &id in &which {
            self.status.insert(id, SourceStatus::Loading);
        }
        self.net.fetch(&which, &self.library.settings.langs);
    }

    /// Refreshes if nothing has been fetched for a while.
    pub fn refresh_if_stale(&mut self) {
        let newest = self.library.fetched_at.values().copied().max().unwrap_or(0);
        if now_unix() - newest > STALE_SECS {
            self.refresh();
        }
    }

    pub fn apply(&mut self, msg: Msg) {
        match msg {
            Msg::Fetched { source, result: Ok(f), at } => {
                self.status.insert(source, SourceStatus::Ok { count: f.releases.len(), signed_in: f.signed_in, note: f.note });
                self.library.fetched_at.insert(source, at);
                self.library.ingest(f.releases, at);
                self.changed();
            }
            Msg::Fetched { source, result: Err(e), .. } => {
                self.status.insert(source, SourceStatus::Failed(e.message));
            }
            Msg::Account { source, account } => {
                let Some(form) = &mut self.form else { return };
                match account {
                    Ok(account) => {
                        for ((s, key), edit) in form.fields.iter_mut() {
                            if *s == source {
                                *edit = TextEdit::new(account.as_ref().and_then(|a| a.get(*key)).cloned().unwrap_or_default());
                            }
                        }
                        form.loaded.push(source);
                    }
                    Err(e) => form.message = Some(format!("{}: Keychain: {e}", source.name())),
                }
            }
            Msg::Saved { source, result } => {
                if let Some(form) = &mut self.form {
                    form.message = Some(match result {
                        Ok(()) => format!("{} account saved", source.name()),
                        Err(e) => format!("{}: couldn't save: {e}", source.name()),
                    });
                }
            }
            Msg::Pushed { source, result: Err(e) } => {
                let note = Some(format!("couldn't sync read state: {e}"));
                let (count, signed_in) = match self.status.get(&source) {
                    Some(SourceStatus::Ok { count, signed_in, .. }) => (*count, *signed_in),
                    _ => (0, false),
                };
                self.status.insert(source, SourceStatus::Ok { count, signed_in, note });
            }
            Msg::Pushed { result: Ok(()), .. } => {}
            Msg::WriteFailed(e) => eprintln!("mantracks: {e}"),
        }
    }

    /// Drains worker results; true when anything changed.
    pub fn poll(&mut self) -> bool {
        let msgs = self.net.inbox.drain();
        let any = !msgs.is_empty();
        for m in msgs {
            self.apply(m);
        }
        any
    }

    // Read state.

    pub fn set_read(&mut self, keys: &[String], read: bool) {
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        let releases: Vec<Release> =
            keys.iter().filter_map(|k| self.feed.entry(k)).filter(|e| e.read != read).flat_map(|e| e.releases.iter().cloned()).collect();
        self.library.mark(&self.feed, &keys, read, now_unix());
        self.net.push_read(releases, read);
        self.changed();
    }

    pub fn toggle_read(&mut self, key: &str) {
        let Some(read) = self.feed.entry(key).map(|e| e.read) else { return };
        self.set_read(&[key.to_string()], !read);
    }

    pub fn mark_visible_read(&mut self) {
        let keys: Vec<String> = self.visible.iter().map(|&i| self.feed.entries[i].key.clone()).collect();
        self.set_read(&keys, true);
    }

    pub fn mark_earlier_read(&mut self, key: &str) {
        let Some(e) = self.feed.entry(key) else { return };
        let keys: Vec<String> = Library::earlier(&self.feed, e).into_iter().map(|e| e.key.clone()).collect();
        self.set_read(&keys, true);
    }

    /// Opens a release's page and marks its entry read.
    pub fn open(&mut self, entry: &str, release: usize, tx: &mut Tx) {
        let Some(url) = self.feed.entry(entry).and_then(|e| e.releases.get(release)).map(|r| r.url.clone()) else { return };
        let _ = tx.open_url(&url);
        if self.feed.entry(entry).is_some_and(|e| !e.read) {
            self.set_read(&[entry.to_string()], true);
        }
    }

    // Feed interaction.

    /// A row tap: finishes a merge in progress, or opens the chapter.
    pub fn tap_row(&mut self, entry: &str, tx: &mut Tx) {
        if let Some((a, _)) = self.merging.take() {
            if let Some(e) = self.feed.entry(entry) {
                let b = self.feed.groups[e.group].members[0].clone();
                self.library.link(a, b);
                self.changed();
            }
            return;
        }
        self.open(entry, 0, tx);
    }

    pub fn set_unread_only(&mut self, on: bool) {
        self.library.settings.unread_only = on;
        self.changed();
    }

    pub fn start_merge(&mut self, entry: &str) {
        if let Some(e) = self.feed.entry(entry) {
            let g = &self.feed.groups[e.group];
            self.merging = Some((g.members[0].clone(), g.title.clone()));
            self.sheet = None;
        }
    }

    pub fn split(&mut self, series: &SeriesRef) {
        self.library.split(series);
        self.changed();
    }

    // Settings.

    pub fn open_settings(&mut self) {
        let mut fields = BTreeMap::new();
        for src in &self.net.sources {
            for f in src.account_fields() {
                fields.insert((src.id(), f.key), TextEdit::new(""));
            }
        }
        self.form = Some(Form { fields, langs: TextEdit::new(self.library.settings.langs.join(", ")), loaded: Vec::new(), message: None });
        self.sheet = Some(Sheet::Settings);
        self.net.load_accounts();
    }

    pub fn close_sheet(&mut self) {
        if self.sheet == Some(Sheet::Settings) {
            self.apply_langs();
            self.form = None;
        }
        self.sheet = None;
    }

    fn apply_langs(&mut self) {
        let Some(form) = &self.form else { return };
        let langs: Vec<String> = form.langs.text.split([',', ' ']).map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect();
        if langs != self.library.settings.langs {
            self.library.settings.langs = langs;
            self.changed();
        }
    }

    pub fn save_account(&mut self, source: SourceId) {
        let Some(form) = &mut self.form else { return };
        let account: Account =
            form.fields.iter().filter(|((s, _), _)| *s == source).map(|((_, k), v)| (k.to_string(), v.text.trim().to_string())).collect();
        form.message = Some(format!("Saving {}…", source.name()));
        self.net.save_account(source, account);
    }

    pub fn toggle_source(&mut self, source: SourceId) {
        let d = &mut self.library.settings.disabled;
        if !d.remove(&source) {
            d.insert(source);
        }
        self.changed();
    }
}

fn library_path() -> Option<PathBuf> {
    Some(rune::dirs::AppDirs::new(APP_ID)?.data().join("library.json"))
}

fn setup(s: &mut State, waker: rune::Waker) {
    s.net.inbox.set_waker(waker);
}

fn poll(s: &mut State, _t: f64, _tx: &mut Tx) -> bool {
    s.poll()
}

fn init() -> State {
    State::load()
}

pub fn spec() -> AppSpec<State> {
    let mut spec = AppSpec::new("Mantracks", PHONE_SIZE, init, view::view);
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    spec.scenes = demo::SCENES;
    spec
}

pub fn app() -> App<State> {
    let app = App::new(spec());
    let handle = app.handle();
    // Not run by headless renders and tests, so they never touch the network.
    app.on_ready(move |_| handle.update(|s: &mut State, _| s.refresh_if_stale()))
        .on_visibility(|s: &mut State, visible, _| if visible { s.refresh_if_stale() })
}

/// Runs the app: a desktop window on the Mac (or a headless render when given `--snap` and
/// friends), `UIApplicationMain` on iOS. Never returns on iOS.
pub fn start() {
    app().run();
}

/// iOS entry point, called from `ios/Mantracks/main.c`.
#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn mantracks_main() {
    start();
}

#[cfg(test)]
mod tests;
