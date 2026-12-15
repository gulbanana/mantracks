//! Shared look (iOS-sized type, icons, buttons, source colours) and the sheets the feed opens.
//! Under `rune dev`, edits to function bodies here patch live (see `rune.toml`).

pub mod detail;
pub mod settings;

use rune::tok::Theme;
use rune::{Color, El, Icon, Tx, col, el, icon, oklch, text};

use crate::State;
use crate::model::SourceId;

// iOS-sized type (Rune's `tok::type_` scale is desktop-sized).
pub const LARGE_TITLE: rune::TextStyle = rune::TextStyle::new(34.0, 700.0);
pub const TITLE: rune::TextStyle = rune::TextStyle::new(22.0, 700.0);
pub const HEADLINE: rune::TextStyle = rune::TextStyle::new(17.0, 600.0);
pub const BODY: rune::TextStyle = rune::TextStyle::new(17.0, 400.0);
pub const SUBHEAD: rune::TextStyle = rune::TextStyle::new(15.0, 400.0);
pub const FOOTNOTE: rune::TextStyle = rune::TextStyle::new(13.0, 400.0);
pub const FOOTNOTE_BOLD: rune::TextStyle = rune::TextStyle::new(13.0, 600.0);
pub const SUBHEAD_BOLD: rune::TextStyle = rune::TextStyle::new(15.0, 600.0);
pub const BADGE: rune::TextStyle = rune::TextStyle::new(11.0, 700.0);

/// Content column cap, so rows don't stretch edge to edge on iPad and wide desktop windows.
pub const MAX_W: f32 = 720.0;
pub const PAD_X: f32 = 20.0;
/// Minimum touch target.
pub const TAP: f32 = 44.0;

pub static CHECK: Icon = Icon {
    name: "mt-check",
    view: 24.0,
    body: r#"<path d="M6 12.5l4 4L18 8" stroke="currentColor" stroke-width="2.2" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static REFRESH: Icon = Icon {
    name: "mt-refresh",
    view: 24.0,
    body: r#"<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round"/><path d="M19.5 4.5v4.5H15" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static SLIDERS: Icon = Icon {
    name: "mt-sliders",
    view: 24.0,
    body: r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round"/><circle cx="15" cy="7" r="2.2" stroke="currentColor" stroke-width="2" fill="none"/><circle cx="9" cy="17" r="2.2" stroke="currentColor" stroke-width="2" fill="none"/>"#,
};
pub static MORE: Icon = Icon {
    name: "mt-more",
    view: 24.0,
    body: r#"<circle cx="6" cy="12" r="1.7" fill="currentColor"/><circle cx="12" cy="12" r="1.7" fill="currentColor"/><circle cx="18" cy="12" r="1.7" fill="currentColor"/>"#,
};
pub static CHEVRON: Icon = Icon {
    name: "mt-chevron",
    view: 24.0,
    body: r#"<path d="M9.5 6l6 6-6 6" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub fn accent(dark: bool) -> Color {
    rune::tok::accent(0, dark)
}

pub fn danger(dark: bool) -> Color {
    if dark { oklch(0.70, 0.17, 25.0) } else { oklch(0.58, 0.20, 25.0) }
}

pub fn source_color(s: SourceId, dark: bool) -> Color {
    let hue = match s {
        SourceId::MangaDex => 45.0,
        SourceId::Dynasty => 255.0,
        SourceId::Comix => 185.0,
    };
    oklch(if dark { 0.68 } else { 0.58 }, 0.14, hue)
}

/// A small coloured source tag: `MD`, `DY`, `CX`.
pub fn badge(s: SourceId, dark: bool) -> El {
    el().h(18.0)
        .px(5.0)
        .radius(4.0)
        .center()
        .fill(source_color(s, dark))
        .child(text(s.short()).font(BADGE).color(oklch(0.99, 0.0, 0.0)))
}

/// A 44 pt square icon button.
pub fn icon_button(key: &str, label: &str, glyph: &'static Icon, color: Color, t: &Theme) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .size(TAP, TAP)
        .radius(TAP / 2.0)
        .center()
        .press_fill(t.press)
        .child(icon(glyph, 24.0).color(color))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Plain,
    Destructive,
}

/// A full-width 50 pt button.
pub fn button(key: &str, label: impl Into<String>, kind: Kind, t: &Theme, dark: bool) -> El {
    let (fill, fg) = match kind {
        Kind::Primary => (accent(dark), oklch(0.99, 0.0, 0.0)),
        Kind::Plain => (t.control_off, t.text),
        Kind::Destructive => (t.control_off, danger(dark)),
    };
    el().key(key)
        .role("button")
        .w_full()
        .h(50.0)
        .px(16.0)
        .radius(12.0)
        .center()
        .fill(fill)
        .press_fill(t.press)
        .child(text(label.into()).font(HEADLINE).color(fg).truncate())
}

/// A bottom sheet over a dimmed backdrop; tapping outside or Escape closes it.
pub fn sheet(key: &str, height: Option<f32>, bottom_inset: f32, t: &Theme, content: El) -> El {
    let mut panel = col()
        .key(key)
        .role("dialog")
        .w_full()
        .max_w(MAX_W)
        .self_center()
        .pb(bottom_inset)
        .fill(t.bg)
        .radius(16.0)
        .shadow(0.0, 24.0, t.shadow)
        .modal_tx(true, |s: &mut State, _: &mut Tx| s.close_sheet())
        .on_escape(|s: &mut State, _: &mut Tx| s.close_sheet())
        .child(el().w(36.0).h(5.0).radius(2.5).fill(t.separator).self_center().mt(6.0))
        .child(content);
    if let Some(h) = height {
        panel = panel.h(h);
    }
    col().key("sheet-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .justify_end()
        .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.4 })
        .child(panel)
}

/// A grey caption over a group of controls.
pub fn caption(s: impl Into<String>, t: &Theme) -> El {
    text(s.into().to_uppercase()).font(FOOTNOTE).color(t.text_secondary).pt(12.0).pb(2.0)
}

/// Rounded inset group, as in an iOS inset-grouped list.
pub fn group() -> El {
    col().w_full().radius(12.0).fill(Color { r: 0.5, g: 0.5, b: 0.5, a: 0.10 })
}
