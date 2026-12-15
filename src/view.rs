//! The app's view: a large title over a long, virtualized, tappable list.
//! Under `rune dev`, edits to function bodies in this file patch live without restarting.

use rune::tok;
use rune::{Cx, El, GrowthSpec, ScrollSpec, TextStyle, col, el, oklch, row, text};

use crate::{ITEM_COUNT, State};

// iOS-sized type (Rune's `tok::type_` scale is desktop-sized).
const LARGE_TITLE: TextStyle = TextStyle::new(34.0, 700.0);
const BODY: TextStyle = TextStyle::new(17.0, 400.0);
const SUBHEAD: TextStyle = TextStyle::new(15.0, 400.0);
const BADGE: TextStyle = TextStyle::new(15.0, 600.0);

/// Row height in points (above the 44 pt minimum touch target).
pub const ROW_H: f32 = 64.0;
/// Content column cap, so rows don't stretch edge to edge on iPad and wide desktop windows.
pub const MAX_W: f32 = 720.0;
const PAD_X: f32 = 20.0;
const BADGE_SIZE: f32 = 40.0;
const GAP: f32 = 12.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let [top, right, bottom, left] = cx.safe_area();

    let status = match s.selected {
        Some(i) => format!("{ITEM_COUNT} tracks · Track {} selected", i + 1),
        None => format!("{ITEM_COUNT} tracks"),
    };
    let header = col()
        .w_full()
        .px(PAD_X)
        .pt(12.0)
        .pb(12.0)
        .gap(4.0)
        .child(text("Mantracks").key("title").role("heading").font(LARGE_TITLE).color(t.text))
        .child(text(status).key("status").font(SUBHEAD).color(t.text_secondary));

    // Only the rows in (or near) the viewport are built and laid out.
    let rows = col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(
        ITEM_COUNT,
        ROW_H,
        |_: &State, i| format!("row-{i}").into(),
        move |s: &State, i| list_row(s, i, dark),
    );

    let column = col().w_full().max_w(MAX_W).self_center().child(header).child(rows);

    // Content scrolls under the status bar and home indicator; the safe area pads it so the first
    // and last rows can still be read and tapped, and clears the notch in landscape.
    let content = col().w_full().pt(top).pb(bottom).pl(left).pr(right).child(column);

    col()
        .key("list")
        .w_full()
        .h_full()
        .fill(t.bg)
        .scroll(ScrollSpec::default())
        .child(content)
}

fn list_row(s: &State, i: usize, dark: bool) -> El {
    let t = tok::theme(dark);
    let n = i + 1;
    let hue = (i as f32 * 37.0) % 360.0;

    let badge = el()
        .size(BADGE_SIZE, BADGE_SIZE)
        .radius(10.0)
        .fill(oklch(if dark { 0.6 } else { 0.68 }, 0.14, hue))
        .center()
        .child(text(n.to_string()).font(BADGE).color(oklch(0.99, 0.0, 0.0)));

    let lines = col()
        .grow(1.0)
        .shrink()
        .gap(2.0)
        .child(text(format!("Track {n}")).font(BODY).color(t.text).truncate())
        .child(
            text(format!("Placeholder row {n} of {ITEM_COUNT}"))
                .font(SUBHEAD)
                .color(t.text_secondary)
                .truncate(),
        );

    // Inset hairline under the text, as in a UIKit plain list.
    let separator = el()
        .h(0.5)
        .fill(t.separator)
        .pin(Some(PAD_X + BADGE_SIZE + GAP), None, Some(0.0), Some(0.0));

    let mut r = row()
        .role("button")
        .label(format!("Track {n}"))
        .w_full()
        .h(ROW_H)
        .px(PAD_X)
        .gap(GAP)
        .items_center()
        .press_fill(t.press)
        .on_press(move |s: &mut State| s.selected = Some(i))
        .child(badge)
        .child(lines)
        .child(separator);
    if s.selected == Some(i) {
        r = r.fill(tok::accent(0, dark).alpha(0.16));
    }
    r
}
