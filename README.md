# Mantracks

A manga update tracker for iPhone and iPad, built with [Rune](https://github.com/anomalyco/rune).
It pulls new chapters from several sites, merges the same title and chapter across them, and
shows one feed with read/unread state that holds wherever the chapter turns up. The whole app is
one Rust crate; a minimal Xcode project in `ios/` packages it as an iOS app.

## Sources

| Source | Public feed | Signed in | Read sync |
| --- | --- | --- | --- |
| MangaDex | newest chapters site-wide (`/chapter`) | followed-manga feed, via a personal API client (client id + secret + username + password) | yes: read markers in and out |
| Dynasty Reader | Recently Added (`added.json` + Atom feed for times) | — | — |
| Comix (comix.li; also .st, .ws) | homepage "Latest Updates" (series-level, links to the series page) | experimental: paste a signed-in browser's cookies; tries `/api/v1/user/following-feed` | — |

Accounts are entered in Settings and stored in the Keychain; nothing secret is in the repo or the
saved library. Comix signs in through a captcha, and its chapter APIs need a request signature
made by obfuscated JavaScript, so the app doesn't sign in or sign requests itself.

## How merging and read state work

- Series from any source join one title when they share a normalised title or alternative title,
  or a cross-site id (AniList, MAL, MangaUpdates, MangaDex). Same title + same chapter number =
  one feed row, with a link per source.
- Manual overrides: "Merge with another title…" then tap the other row; "Separate …" splits a
  series back out and stops automatic merging for it.
- Read marks are stored per (series, chapter) with a time and read across the whole title, so a
  chapter read on MangaDex stays read when Dynasty posts it later. A manual mark beats what a
  source says. Opening a row marks it read.

## Layout

| Path | What it is |
| --- | --- |
| `src/lib.rs` | App state and actions, `app()`, and the iOS entry point `mantracks_main` |
| `src/model.rs` | `Release` (one chapter at one source), ids, chapter/title normalisation, time parsing |
| `src/library.rs` | The saved library: releases, read marks, merge/split overrides, settings; the merged feed |
| `src/sources/` | The `Source` trait and one plugin per site; `fixtures/` holds recorded responses for tests |
| `src/secrets.rs` | Source accounts in the Keychain |
| `src/sync.rs` | Worker threads for network, Keychain and disk, waking the UI |
| `src/view.rs`, `src/ui/` | The feed, the entry sheet, Settings |
| `src/demo.rs` | Demo data and `--scene`s from the fixtures |
| `src/tests.rs` | Headless UI tests (parsers and merging have unit tests in their modules) |
| `src/main.rs` | Desktop entry point; `cargo run -- fetch [source]` prints live fetches |
| `ios/Mantracks.xcodeproj` | Xcode project: a C `main` that calls into the Rust static library |
| `ios/Mantracks/Mantracks.xcconfig` | Bundle ID, team, deployment target, linked frameworks |
| `ios/build-rust.sh` | Xcode's "Build Rust" phase: `cargo rustc --crate-type staticlib` for the SDK being built |
| `scripts/check` | Headless verification |
| `scripts/ios` | Build/run on simulator or device from the command line |

## Develop

```sh
scripts/check            # tests + iOS compile check + snapshots in target/snap/ (no simulator)
scripts/check --quick    # just cargo test
cargo run                # the UI in a Mac window (393x852, iPhone-sized)
rune dev                 # same, with live hot-patching of src/view.rs
cargo run -- --snap out.png --size 1024x1366 --scale 2 --theme dark --scene demo   # one headless render
cargo run -- fetch            # fetch every source once and print what came back (no UI)
cargo run -- fetch mangadex   # one source; uses accounts saved in the Keychain
```

## Run on iOS

```sh
scripts/ios sim                            # iPhone 16 Pro simulator
scripts/ios sim "iPad Pro 13-inch (M4)"    # any name from `scripts/ios devices`
scripts/ios device                         # first paired iPhone/iPad (USB or same Wi-Fi)
scripts/ios device attolis                 # a specific device by name
CONFIGURATION=Release scripts/ios device   # optimised build
scripts/ios open                           # open in Xcode; then pick a destination and Run (⌘R)
```

Xcode's Debug configuration builds the Rust crate with cargo's dev profile (dependencies optimised,
so it still runs smoothly) and Release with `--release`. Signing is automatic for team
`Q9GND772LL`; a new device is registered the first time `scripts/ios device` builds for it.

## Prerequisites

- Xcode with the iOS platform, signed in to the developer team (Xcode ▸ Settings ▸ Accounts).
- `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`
- Optional: the `rune` CLI (`cargo install --git https://github.com/anomalyco/rune --rev <rev> rune-cli`)
  for `rune dev` and `rune check`.

## Rune pin

Pinned to Rune `dev` revision `1cea1088fa63`. Update `rune` and every `[patch.crates-io]` entry
together (`rune pins sync`), then run `rune check --pins-only` and `scripts/check`. If a Rune
update makes the iOS link fail with undefined symbols, rerun

```sh
IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo rustc --lib --crate-type staticlib --target aarch64-apple-ios-sim -- --print native-static-libs
```

and add any new frameworks to `OTHER_LDFLAGS` in `ios/Mantracks/Mantracks.xcconfig`.
