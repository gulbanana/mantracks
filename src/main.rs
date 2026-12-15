//! Desktop development entry point: `cargo run` (or `rune dev`) opens the iOS UI in a Mac window,
//! and `cargo run -- --snap out.png` renders it headlessly. iOS builds use `mantracks_main` in
//! `lib.rs` instead.
//!
//! `cargo run -- fetch [mangadex|dynasty|comix]` fetches sources once and prints the releases,
//! using accounts saved in the Keychain, without opening a window or touching the library.

#![forbid(unsafe_code)]

use mantracks::model::{SourceId, age, now_unix};
use mantracks::sources::{self, FetchCx, Http};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("fetch") {
        std::process::exit(fetch(&args[1..]));
    }
    mantracks::start();
}

fn fetch(which: &[String]) -> i32 {
    let http = Http::default();
    let langs = vec!["en".to_string()];
    let mut failed = 0;
    for src in sources::all() {
        let id = src.id();
        if !which.is_empty() && !which.iter().any(|w| SourceId::parse(w) == Some(id)) {
            continue;
        }
        let account = mantracks::secrets::load(id).ok().flatten();
        let cx = FetchCx { http: &http, account: account.as_ref(), langs: &langs };
        match src.fetch(&cx) {
            Ok(f) => {
                println!("== {} ({} releases, {})", id.name(), f.releases.len(), if f.signed_in { "signed in" } else { "public" });
                if let Some(n) = f.note {
                    println!("   note: {n}");
                }
                let now = now_unix();
                for r in f.releases.iter().take(15) {
                    let read = match r.read_at_source {
                        Some(true) => " [read]",
                        _ => "",
                    };
                    println!(
                        "  {:>4} {} · ch {} · {}{read}\n       {}",
                        age(now, r.published),
                        r.series_title,
                        r.chapter.as_deref().unwrap_or("-"),
                        r.group.as_deref().unwrap_or("-"),
                        r.url
                    );
                }
            }
            Err(e) => {
                failed += 1;
                println!("== {} failed: {e}", id.name());
            }
        }
    }
    i32::from(failed > 0)
}
