//! Mantracks: one Rust crate that is the whole UI.
//!
//! - On iOS, the Xcode project in `ios/` links this crate as a static library and its C `main`
//!   calls [`mantracks_main`], which hands control to UIKit through `rune::run`.
//! - On the Mac, `cargo run` opens the same UI in a desktop window (development only), and
//!   `cargo run -- --snap out.png` renders it headlessly.
//! - `cargo test` drives the UI through Rune's headless `Runtime` (taps, touch scrolling, safe
//!   area, iPhone and iPad sizes) without any iOS build.

pub mod view;

use rune::{App, AppSpec};

/// How many rows the placeholder list shows.
pub const ITEM_COUNT: usize = 200;

/// iPhone 16 / 17 logical size in points, the default for desktop preview and `--snap`.
pub const PHONE_SIZE: (f32, f32) = (393.0, 852.0);

#[derive(Default)]
pub struct State {
    /// The most recently tapped row.
    pub selected: Option<usize>,
}

pub fn spec() -> AppSpec<State> {
    AppSpec {
        scenes: &[("selected", |s| s.selected = Some(2))],
        ..AppSpec::new("Mantracks", PHONE_SIZE, State::default, view::view)
    }
}

pub fn app() -> App<State> {
    App::new(spec())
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
