//! Desktop development entry point: `cargo run` (or `rune dev`) opens the iOS UI in a Mac window,
//! and `cargo run -- --snap out.png` renders it headlessly. iOS builds use `mantracks_main` in
//! `lib.rs` instead.

#![forbid(unsafe_code)]

fn main() {
    mantracks::start();
}
