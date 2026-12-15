//! Source accounts in the Keychain (Rune's `credentials`, generic passwords), one entry per
//! source holding its fields as JSON. Nothing secret is ever written to the library file or the
//! repo. Every call blocks; call them from worker threads only.
//!
//! Headless runs (`--snap`, tests built through `App::headless_runtime`) get Rune's in-memory
//! store, so they never touch the real Keychain.

use rune::credentials::Credentials;

use crate::model::SourceId;
use crate::sources::Account;

/// The system Keychain; unit tests (which build their own `Runtime`, so Rune can't tell them from
/// the app) get one shared in-memory store instead.
fn store() -> Credentials {
    #[cfg(test)]
    {
        static MEMORY: std::sync::LazyLock<Credentials> = std::sync::LazyLock::new(Credentials::memory);
        MEMORY.clone()
    }
    #[cfg(not(test))]
    Credentials::system()
}

fn service(source: SourceId) -> String {
    format!("com.agilepc.mantracks.account.{source}")
}

pub fn load(source: SourceId) -> Result<Option<Account>, String> {
    let found = store().read(&service(source)).map_err(|e| e.to_string())?;
    Ok(found.and_then(|c| serde_json::from_slice(c.secret()).ok()))
}

/// Saves `account`, or deletes the entry when every field is blank.
pub fn save(source: SourceId, account: &Account) -> Result<(), String> {
    let store = store();
    if account.values().all(|v| v.trim().is_empty()) {
        store.delete(&service(source)).map(|_| ()).map_err(|e| e.to_string())
    } else {
        let json = serde_json::to_vec(account).map_err(|e| e.to_string())?;
        store.write(&service(source), "default", &json).map_err(|e| e.to_string())
    }
}
