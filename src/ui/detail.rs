//! The entry sheet: every source a chapter is on, read controls, and merge/split of its title.

use rune::{Cx, El, Tx, col, el, icon, row, text};

use super::{CHEVRON, Kind, PAD_X, SUBHEAD, TITLE, badge, button, caption, group};
use crate::State;
use crate::library::{Entry, Library};
use crate::model::age;

pub fn sheet(s: &State, cx: &mut Cx<State>, entry: &Entry, now: i64) -> El {
    let dark = cx.system_dark();
    let t = rune::tok::theme(dark);
    let [_, _, bottom, _] = cx.safe_area();
    let group_info = &s.feed.groups[entry.group];
    let key = entry.key.clone();

    let mut chapter = entry.chapter_label();
    if let Some(title) = entry.chapter_title() {
        chapter = format!("{chapter} · {title}");
    }

    let mut links = group();
    for (i, r) in entry.releases.iter().enumerate() {
        let key = key.clone();
        let mut meta: Vec<String> = r.group.iter().cloned().collect();
        meta.extend(r.lang.clone());
        meta.push(age(now, r.published));
        let line = row()
            .key(format!("open-{i}"))
            .role("link")
            .label(format!("Open on {}", r.source.name()))
            .w_full()
            .h(56.0)
            .px(14.0)
            .gap(10.0)
            .items_center()
            .press_fill(t.press)
            .on_press(move |s: &mut State, tx: &mut Tx| s.open(&key, i, tx))
            .child(badge(r.source, dark))
            .child(
                col().grow(1.0).shrink().gap(1.0)
                    .child(text(format!("Read on {}", r.source.name())).font(super::BODY).color(t.text).truncate())
                    .child(text(meta.join(" · ")).font(super::FOOTNOTE).color(t.text_secondary).truncate()),
            )
            .child(icon(&CHEVRON, 18.0).color(t.text_secondary));
        links = links.child(line);
    }

    let toggle = {
        let key = key.clone();
        let label = if entry.read { "Mark as unread" } else { "Mark as read" };
        button("toggle-read", label, if entry.read { Kind::Plain } else { Kind::Primary }, &t, dark)
            .on_press(move |s: &mut State| s.toggle_read(&key))
    };
    let mut actions = col().w_full().gap(10.0).child(toggle);
    let earlier_unread = Library::earlier(&s.feed, entry).iter().filter(|e| !e.read).count();
    if earlier_unread > 0 {
        let key = key.clone();
        actions = actions.child(
            button("earlier-read", format!("Mark {earlier_unread} earlier read"), Kind::Plain, &t, dark)
                .on_press(move |s: &mut State| s.mark_earlier_read(&key)),
        );
    }
    actions = actions.child({
        let key = key.clone();
        button("merge", "Merge with another title…", Kind::Plain, &t, dark).on_press(move |s: &mut State| s.start_merge(&key))
    });

    // Series that make up this title, each separable when there's more than one.
    let mut members = col().w_full().gap(10.0);
    if group_info.members.len() > 1 {
        for (i, m) in group_info.members.iter().enumerate() {
            let title = s
                .library
                .releases
                .values()
                .find(|r| r.series_ref() == *m)
                .map(|r| r.series_title.clone())
                .unwrap_or_else(|| m.id.clone());
            let m = m.clone();
            members = members.child(
                button(&format!("split-{i}"), format!("Separate {} “{title}”", m.source.name()), Kind::Destructive, &t, dark)
                    .on_press(move |s: &mut State| s.split(&m)),
            );
        }
    }

    let content = col()
        .w_full()
        .px(PAD_X)
        .pt(12.0)
        .pb(16.0)
        .gap(8.0)
        .child(text(group_info.title.clone()).key("detail-title").role("heading").font(TITLE).color(t.text).wrap())
        .child(text(chapter).font(SUBHEAD).color(t.text_secondary).wrap())
        .child(caption(if entry.releases.len() > 1 { "Sources" } else { "Source" }, &t))
        .child(links)
        .child(el().h(8.0))
        .child(actions)
        .child(if group_info.members.len() > 1 {
            col().w_full().gap(8.0).child(caption(format!("Merged from {} series", group_info.members.len()), &t)).child(members)
        } else {
            el()
        });

    super::sheet("detail", None, bottom, &t, content)
}
