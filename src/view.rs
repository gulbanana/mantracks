//! The single-page feed: a header with status and filters over a virtualized list of chapters,
//! newest first. Tap a row to read it (it's marked read); the check toggles read; the ••• button
//! (or a long press) opens the entry sheet. Under `rune dev`, edits to function bodies here patch
//! live.

use rune::{Cx, El, GrowthSpec, ScrollSpec, Tx, col, el, row, spacer, text};

use crate::model::{SourceId, age};
use crate::ui::{
    self, BODY, CHECK, FOOTNOTE, HEADLINE, LARGE_TITLE, MAX_W, MORE, PAD_X, REFRESH, SLIDERS, SUBHEAD, TAP, accent, badge, danger,
    icon_button,
};
use crate::{Sheet, SourceStatus, State};

/// Row height in points.
pub const ROW_H: f32 = 84.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = rune::tok::theme(dark);
    let [top, right, bottom, left] = cx.safe_area();
    let now_ms = cx.unix_ms();
    let now = now_ms / 1000;
    // Rebuild each minute so ages ("5m") stay current.
    cx.wake_at_unix((now_ms / 60_000 + 1) * 60_000);

    let unread = s.feed.unread();
    let status = if s.refreshing() {
        "Refreshing…".to_string()
    } else {
        let mut parts = vec![format!("{unread} unread")];
        if let Some(&at) = s.library.fetched_at.values().max() {
            parts.push(match age(now, at).as_str() {
                "now" => "updated just now".to_string(),
                a => format!("updated {a} ago"),
            });
        }
        parts.join(" · ")
    };

    let mut header = col()
        .w_full()
        .px(PAD_X)
        .pt(4.0)
        .pb(8.0)
        .gap(4.0)
        .child(
            row().w_full().items_center().gap(4.0)
                .child(text("Mantracks").key("title").role("heading").font(LARGE_TITLE).color(t.text).shrink().truncate())
                .child(spacer())
                .child(icon_button("refresh", "Refresh", &REFRESH, accent(dark), &t).on_press(|s: &mut State| s.refresh()))
                .child(icon_button("settings", "Settings", &SLIDERS, accent(dark), &t).on_press(|s: &mut State| s.open_settings())),
        )
        .child(text(status).key("status").font(SUBHEAD).color(t.text_secondary));

    for (id, st) in &s.status {
        if let SourceStatus::Failed(e) = st {
            header = header.child(text(format!("{}: {e}", id.name())).key(format!("error-{id}")).font(FOOTNOTE).color(danger(dark)).wrap());
        }
    }

    // Filter and bulk action.
    let unread_only = s.library.settings.unread_only;
    let segment = |key: &str, label: &str, on: bool, value: bool| {
        el().key(key)
            .role("tab")
            .label(label)
            .checked(on)
            .grow(1.0)
            .h(32.0)
            .radius(8.0)
            .center()
            .fill(if on { t.card } else { rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 } })
            .on_press(move |s: &mut State| s.set_unread_only(value))
            .child(text(label.to_string()).font(ui::FOOTNOTE_BOLD).color(t.text))
    };
    let filter = row()
        .w(180.0)
        .h(36.0)
        .padding(2.0)
        .radius(10.0)
        .fill(t.control_off)
        .child(segment("filter-unread", "Unread", unread_only, true))
        .child(segment("filter-all", "All", !unread_only, false));
    let mut tools = row().w_full().h(TAP).items_center().child(filter).child(spacer());
    if !s.visible.is_empty() && s.visible.iter().any(|&i| !s.feed.entries[i].read) {
        tools = tools.child(
            el().key("mark-all")
                .role("button")
                .label("Mark all read")
                .h(TAP)
                .px(4.0)
                .center()
                .on_press(|s: &mut State| s.mark_visible_read())
                .child(text("Mark all read").font(ui::SUBHEAD_BOLD).color(accent(dark))),
        );
    }
    header = header.child(tools);

    if let Some((_, title)) = &s.merging {
        header = header.child(
            row()
                .key("merge-banner")
                .w_full()
                .padding(12.0)
                .gap(8.0)
                .radius(12.0)
                .items_center()
                .fill(accent(dark).alpha(0.16))
                .child(text(format!("Tap the title to merge with “{title}”")).font(SUBHEAD).color(t.text).grow(1.0).shrink().wrap())
                .child(
                    el().key("merge-cancel").role("button").h(TAP).px(8.0).center()
                        .on_press(|s: &mut State| s.merging = None)
                        .child(text("Cancel").font(HEADLINE).color(accent(dark))),
                ),
        );
    }

    let list = if s.visible.is_empty() {
        let (title, hint) = if s.feed.entries.is_empty() {
            ("No updates yet", "Refresh to fetch from MangaDex, Dynasty and Comix. Sign in under Settings for your own follows.")
        } else {
            ("All caught up", "Nothing unread. Switch to All to see read chapters.")
        };
        col().key("empty").w_full().px(PAD_X).pt(48.0).gap(6.0).items_center()
            .child(text(title).font(HEADLINE).color(t.text))
            .child(text(hint).font(SUBHEAD).color(t.text_secondary).wrap())
    } else {
        // Only the rows in (or near) the viewport are built and laid out.
        col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(
            s.visible.len(),
            ROW_H,
            |_: &State, i| format!("row-{i}").into(),
            move |s: &State, i| feed_row(s, i, now, dark),
        )
    };

    let column = col().w_full().max_w(MAX_W).self_center().child(header).child(list);

    // Content scrolls under the status bar and home indicator; the safe area pads it so the first
    // and last rows can still be read and tapped, and clears the notch in landscape.
    let content = col().w_full().pt(top).pb(bottom).pl(left).pr(right).child(column);

    let mut root = el()
        .key("root")
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(col().key("list").w_full().h_full().scroll(ScrollSpec::default()).child(content));

    match &s.sheet {
        Some(Sheet::Entry(key)) => {
            if let Some(e) = s.feed.entry(key) {
                root = root.child(ui::detail::sheet(s, cx, e, now));
            }
        }
        Some(Sheet::Settings) => root = root.child(ui::settings::sheet(s, cx, now)),
        None => {}
    }
    root
}

fn feed_row(s: &State, i: usize, now: i64, dark: bool) -> El {
    let t = rune::tok::theme(dark);
    let Some(e) = s.visible.get(i).and_then(|&ix| s.feed.entries.get(ix)) else { return el().h(ROW_H) };
    let title = &s.feed.groups[e.group].title;
    let key = e.key.clone();

    let mut chapter = e.chapter_label();
    if let Some(ct) = e.chapter_title() {
        chapter = format!("{chapter} · {ct}");
    }

    let mut sources: Vec<SourceId> = e.releases.iter().map(|r| r.source).collect();
    sources.dedup();
    let mut meta = row().gap(5.0).items_center().w_full();
    for src in sources {
        meta = meta.child(badge(src, dark));
    }
    let mut detail: Vec<String> = Vec::new();
    detail.extend(e.primary().group.clone());
    detail.push(age(now, e.published));
    meta = meta.child(text(detail.join(" · ")).font(FOOTNOTE).color(t.text_secondary).shrink().truncate().pl(2.0));

    let dim = if e.read { t.text_secondary } else { t.text };
    let dot = el().size(9.0, 9.0).radius(4.5).fill(if e.read { rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 } } else { accent(dark) });

    let lines = col()
        .grow(1.0)
        .shrink()
        .gap(2.0)
        .child(text(title.clone()).font(if e.read { BODY } else { HEADLINE }).color(dim).truncate())
        .child(text(chapter).font(SUBHEAD).color(t.text_secondary).truncate())
        .child(meta);

    let check = {
        let key = key.clone();
        let ring = el()
            .size(26.0, 26.0)
            .radius(13.0)
            .center()
            .border(1.5, if e.read { accent(dark) } else { t.separator })
            .fill(if e.read { accent(dark) } else { rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 } });
        let ring = if e.read { ring.child(rune::icon(&CHECK, 18.0).color(rune::oklch(0.99, 0.0, 0.0))) } else { ring };
        el().key(format!("check-{i}"))
            .role("checkbox")
            .label(if e.read { "Mark unread" } else { "Mark read" })
            .checked(e.read)
            .size(TAP, TAP)
            .center()
            .on_press(move |s: &mut State| s.toggle_read(&key))
            .child(ring)
    };
    let more = {
        let key = key.clone();
        icon_button(&format!("more-{i}"), "Details", &MORE, t.text_secondary, &t)
            .w(36.0)
            .on_press(move |s: &mut State| s.sheet = Some(Sheet::Entry(key.clone())))
    };

    // Inset hairline under the text, as in a UIKit plain list.
    let separator = el().h(0.5).fill(t.separator).pin(Some(PAD_X + 21.0), None, Some(0.0), Some(0.0));

    let (tap_key, hold_key) = (key.clone(), key);
    row()
        .role("button")
        .label(format!("{title}, {}", e.chapter_label()))
        .w_full()
        .h(ROW_H)
        .pl(PAD_X)
        .pr(6.0)
        .gap(12.0)
        .items_center()
        .press_fill(t.press)
        .on_press(move |s: &mut State, tx: &mut Tx| s.tap_row(&tap_key, tx))
        .on_long_press(move |s: &mut State, _, _: &mut Tx| s.sheet = Some(Sheet::Entry(hold_key.clone())))
        .child(dot)
        .child(lines)
        .child(check)
        .child(more)
        .child(separator)
}
