//! Background work: fetching sources, pushing read state, Keychain access and saving the library,
//! each on a worker thread. Results land in an [`Inbox`] that wakes the UI; `poll` drains it on
//! the UI thread (see `State::apply`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use rune::Waker;

use crate::model::{Release, SourceId, now_unix};
use crate::secrets;
use crate::sources::{Account, FetchCx, Fetched, Http, Source, SourceError};

pub enum Msg {
    Fetched { source: SourceId, result: Result<Fetched, SourceError>, at: i64 },
    /// A source's saved account, read for the Settings form.
    Account { source: SourceId, account: Result<Option<Account>, String> },
    Saved { source: SourceId, result: Result<(), String> },
    Pushed { source: SourceId, result: Result<(), SourceError> },
    WriteFailed(String),
}

#[derive(Clone, Default)]
pub struct Inbox(Arc<Mutex<(Vec<Msg>, Option<Waker>)>>);

impl Inbox {
    pub fn send(&self, msg: Msg) {
        let waker = {
            let mut inner = self.0.lock().unwrap();
            inner.0.push(msg);
            inner.1.clone()
        };
        if let Some(w) = waker {
            w();
        }
    }

    pub fn drain(&self) -> Vec<Msg> {
        std::mem::take(&mut self.0.lock().unwrap().0)
    }

    pub fn set_waker(&self, waker: Waker) {
        self.0.lock().unwrap().1 = Some(waker);
    }
}

/// Everything that touches the network, the Keychain or the disk.
pub struct Net {
    pub inbox: Inbox,
    pub sources: Vec<Arc<dyn Source>>,
    http: Arc<Http>,
    /// Where the library is saved; `None` keeps it in memory (tests, demo scenes).
    store: Option<PathBuf>,
    writer: Option<mpsc::Sender<Vec<u8>>>,
}

impl Net {
    pub fn new(sources: Vec<Arc<dyn Source>>, store: Option<PathBuf>) -> Self {
        Net { inbox: Inbox::default(), sources, http: Arc::new(Http::default()), store, writer: None }
    }

    /// No sources and no disk: nothing leaves the process.
    pub fn offline() -> Self {
        Net::new(Vec::new(), None)
    }

    pub fn source(&self, id: SourceId) -> Option<&Arc<dyn Source>> {
        self.sources.iter().find(|s| s.id() == id)
    }

    /// Fetches every listed source in parallel.
    pub fn fetch(&self, which: &[SourceId], langs: &[String]) {
        for src in self.sources.iter().filter(|s| which.contains(&s.id())) {
            let (src, http, inbox, langs) = (src.clone(), self.http.clone(), self.inbox.clone(), langs.to_vec());
            thread::spawn(move || {
                let account = secrets::load(src.id()).ok().flatten();
                let cx = FetchCx { http: &http, account: account.as_ref(), langs: &langs };
                let result = src.fetch(&cx);
                inbox.send(Msg::Fetched { source: src.id(), result, at: now_unix() });
            });
        }
    }

    /// Tells sources that sync read state about a change made in the app.
    pub fn push_read(&self, releases: Vec<Release>, read: bool) {
        for src in self.sources.iter().filter(|s| s.syncs_read()) {
            let mine: Vec<Release> = releases.iter().filter(|r| r.source == src.id()).cloned().collect();
            if mine.is_empty() {
                continue;
            }
            let (src, http, inbox) = (src.clone(), self.http.clone(), self.inbox.clone());
            thread::spawn(move || {
                let account = secrets::load(src.id()).ok().flatten();
                let cx = FetchCx { http: &http, account: account.as_ref(), langs: &[] };
                let result = src.set_read(&cx, &mine, read);
                inbox.send(Msg::Pushed { source: src.id(), result });
            });
        }
    }

    pub fn load_accounts(&self) {
        let ids: Vec<SourceId> = self.sources.iter().filter(|s| !s.account_fields().is_empty()).map(|s| s.id()).collect();
        let inbox = self.inbox.clone();
        thread::spawn(move || {
            for source in ids {
                inbox.send(Msg::Account { source, account: secrets::load(source) });
            }
        });
    }

    pub fn save_account(&self, source: SourceId, account: Account) {
        let inbox = self.inbox.clone();
        thread::spawn(move || {
            let result = secrets::save(source, &account);
            inbox.send(Msg::Saved { source, result });
        });
    }

    /// Saves the library on a writer thread; bursts of saves write only the newest.
    pub fn write(&mut self, bytes: Vec<u8>) {
        let Some(path) = self.store.clone() else { return };
        let writer = self.writer.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel::<Vec<u8>>();
            let inbox = self.inbox.clone();
            thread::spawn(move || {
                while let Ok(mut bytes) = rx.recv() {
                    while let Ok(newer) = rx.try_recv() {
                        bytes = newer;
                    }
                    if let Err(e) = crate::library::write_atomic(&path, &bytes) {
                        inbox.send(Msg::WriteFailed(format!("saving {}: {e}", path.display())));
                    }
                }
            });
            tx
        });
        let _ = writer.send(bytes);
    }
}
