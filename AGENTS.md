# Mantracks

Manga update tracker (MangaDex, Dynasty, Comix → one merged feed with read state) for iPhone +
iPad. The entire app is one Rust crate using [Rune](https://github.com/anomalyco/rune)
(pinned by git rev in `Cargo.toml`). iOS is the only shipping platform; the macOS window and the
headless runtime exist for development and verification. Version control is jj (colocated git).

## Commands

```sh
scripts/check                 # cargo test + cargo check for aarch64-apple-ios{,-sim} + snapshots in target/snap/
scripts/check --quick         # cargo test only
cargo test tapping            # one test (substring filter on the test name)
cargo run                     # UI in a Mac window at iPhone size
rune dev                      # same, hot-patching function bodies in src/view.rs (rune.toml)
target/debug/mantracks --snap out.png --size 393x852 --scale 3 --theme dark [--scene selected] [--tree out.json]
rune check                    # Rune pin / [patch.crates-io] / Cargo.lock consistency, then cargo check
scripts/ios sim ["iPad Pro 13-inch (M4)"]   # build + install + launch on a simulator
scripts/ios device [attolis]                # build + install + launch on a paired device
scripts/ios build sim|device | devices | open
CONFIGURATION=Release scripts/ios device
```

Verify changes headlessly with `scripts/check` and look at the PNGs in `target/snap/` after visual
changes; build for iOS only when the change touches the iOS side or the user asks. The first build
for a new target or profile compiles all of Rune (about a minute); later builds are incremental.

## How the pieces fit

- App: `Source` plugins (`src/sources/`) return `Release`s; `Library` (`src/library.rs`) keeps
  them, merges titles (union–find on normalised titles, cross-site ids, manual links/splits) and
  chapters, and computes the `Feed`; `State` in `src/lib.rs` owns both and the UI actions.
  Network, Keychain and disk run on threads in `src/sync.rs`; results arrive via `AppSpec.poll`.
- The library is `~/Library/Application Support/com.agilepc.mantracks/library.json` (inside the
  app container on iOS). `--snap` and `scripts/check` set `RUNE_DIRS_ROOT` and use `--scene`s from
  `src/demo.rs`, so they never read it. Headless runs never fetch: fetching starts in
  `App::on_ready`, which headless renders and tests skip.
- Never put credentials in code, fixtures or the library: accounts go through `src/secrets.rs`
  (Rune `credentials`, Keychain). Unit tests use an in-memory store.
- Parsers are tested against trimmed real responses in `src/sources/fixtures/`. To see what a
  site returns now: `cargo run -- fetch [source]`.
- HTTP is `ureq` + rustls with the `ring` provider (MangaDex requires TLS 1.3, which Apple's
  Secure Transport behind `native-tls` lacks; aws-lc-rs needs CMake to cross-compile). Keep a
  non-browser User-Agent: MangaDex sends spoofed browser UAs to a challenge page.
- Comix fights scrapers (signed requests from VM-obfuscated JS, captcha login, frequent changes).
  The app reads only its server-rendered homepage JSON and, experimentally, a user-supplied
  session cookie; don't add signature or captcha workarounds.

- `src/lib.rs` owns `State`, `spec()` (title, default size, `--scene` presets) and `app()`;
  `start()` runs it everywhere. On iOS, `ios/Mantracks/main.c` calls the exported
  `mantracks_main`, which calls `start()` → Rune's `App::run` → `UIApplicationMain`. Rune's
  `RuneIosSceneDelegate` (named in `ios/Mantracks/Info.plist`) creates the window; there is no Swift.
- The crate is an `rlib` only. `ios/build-rust.sh` (Xcode's first build phase) builds it with
  `cargo rustc --lib --crate-type staticlib --target aarch64-apple-ios[-sim]` (Debug → dev
  profile, Release → `--release`). Don't add `[lib] crate-type = ["staticlib"]`: every desktop
  build and test run would then also write a large `.a`.
- The script runs cargo under `env -i` (Xcode exports `SDKROOT`, `CC`, and so on, which break
  host build scripts) and adds rustup, Nix and Homebrew bin directories to `PATH`. It copies the
  `.a` into `$BUILT_PRODUCTS_DIR` only when it changed. The project lists that file in its
  Frameworks phase and as the script's output, which is what makes Xcode relink after Rust-only
  changes. Keep that wiring if you edit the project.
- `ios/Mantracks/Mantracks.xcconfig` holds every target setting: bundle ID
  `com.agilepc.mantracks`, team `Q9GND772LL`, automatic signing, iOS 17.0, arm64 only, and
  `OTHER_LDFLAGS`. The pbxproj is hand-written with only project-level defaults; put new settings
  in the xcconfig.
- `OTHER_LDFLAGS` lists the system frameworks the Rust staticlib needs. After a Rune bump or
  enabling a Rune feature, undefined symbols at link time mean the list changed. Regenerate it with
  `IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo rustc --lib --crate-type staticlib --target aarch64-apple-ios-sim -- --print native-static-libs`.
- `Cargo.toml` `[profile.dev]`: line tables only, plus dependencies at `opt-level = 2`. That keeps
  the Debug staticlib around 170 MB instead of 1.3 GB and lets Debug builds scroll smoothly on
  device. Don't use opt-level 1: Rune documents an aarch64 rustc miscompile there.

## Rune: source docs and pitfalls hit here

Rune's docs live in its source. The checkout Cargo fetched is
`~/.cargo/git/checkouts/rune-*/<short rev>/`. Grep `docs/api-index.md` for any `El`/`Cx`/`Tx`/
`App`/`Runtime` method before guessing; also read `IOS.md`, `crates/rune/README.md` (layout rules,
headless CLI) and `examples/` (`ios-hello`, `frosted-bar`, `todo`).

- `virtual_rows` panics unless the same element also has `.growth(GrowthSpec::default())`.
- Elements are `flex-shrink: 0` by default, and text is single-line until `.wrap()`. Use
  `.shrink()`/`.truncate()` in rows.
- A `.scroll(..)` viewport needs a bounded-height ancestor (`.h_full()`), with `.min_h(0.0)` on
  any flex columns in between.
- `El::pin` takes `(left, top, right, bottom)`.
- `rune::tok::type_` sizes are desktop-sized (13 pt). This app defines iOS `TextStyle`s in
  `src/view.rs` (17 pt body, 34 pt large title). Keep touch targets ≥ 44 pt.
- Pad full-screen content with `cx.safe_area()`, which is `[top, right, bottom, left]`. Apply it
  on a full-width wrapper outside any `max_w` column (see `view`) so landscape notches are cleared
  without wasting width.
- Bumping Rune: `rune pins sync` moves `rune` and every `[patch.crates-io]` entry to one rev. The
  `winit` patch was removed on purpose: only Linux uses winit, and on macOS/iOS the entry just
  produced a "patch `winit` was not used" warning. A sync may add it back; decide then whether to
  keep it.

## Headless tests (`src/tests.rs`)

`Runtime::new(State, view, size, Env::new(dark, scale))`, then drive it with
`rt.frame(dt: f64)`, `rt.find(key)` (centre point), `rt.presented(key)` (`([x, y, w, h], _)`),
`rt.pointer_down/up`, `rt.touch(id, TouchPhase, x, y, t)`, `rt.scroll_offset_f64("list")`,
`rt.set_safe_area(..)` and `rt.set_viewport(size, scale)`. Layout changes from a resize or
safe-area change animate on springs, so call `rt.settle_all()` before measuring. Give anything a
test or `--snap` needs to locate a `.key(..)`; virtual rows are keyed `row-{i}` and only exist while
near the viewport. The `--snap` CLI has no safe-area flag, so snapshots render without insets; the
tests cover insets.

## iOS tooling on this machine

- Xcode 27 ships no `Simulator.app` (it has `DeviceHub.app`). Simulators run without a window;
  inspect them with `xcrun simctl io <udid> screenshot out.png`. A screenshot taken right after
  launch can catch the white launch animation, so take another.
- The only simulator runtime installed is iOS 18.1 (`iPhone 16 Pro` is the script's default).
- Devices: iPhone 17e "attolis" (iOS 27, Developer Mode on) and iPad "dinios", both paired.
  Device builds need `-allowProvisioningUpdates -allowProvisioningDeviceRegistration` (already in
  `scripts/ios`). Install and launch with `xcrun devicectl`; you can't see the device's screen, so
  ask the user to confirm what's on it.
- `grep` here is ugrep. To search binaries, use `strings -a <file> | /usr/bin/grep`.
