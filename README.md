# Mantracks

An iPhone and iPad app built with [Rune](https://github.com/anomalyco/rune). The whole UI is
one Rust crate; a minimal Xcode project in `ios/` packages it as an iOS app. It currently shows a
placeholder scrolling list.

## Layout

| Path | What it is |
| --- | --- |
| `src/lib.rs` | App state, `app()`, and the iOS entry point `mantracks_main` |
| `src/view.rs` | The view (large title + virtualized, tappable list) |
| `src/tests.rs` | Headless UI tests |
| `src/main.rs` | Desktop entry point, for development only |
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
cargo run -- --snap out.png --size 1024x1366 --scale 2 --theme dark   # one headless render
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
