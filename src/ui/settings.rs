//! Settings: languages, and per source whether to fetch it, how the last fetch went, and its
//! sign-in fields (kept in the Keychain, loaded when the sheet opens).

use rune::{Align, Cx, El, ScrollSpec, TextEdit, Tx, col, el, row, spacer, text, text_input};

use super::{BODY, FOOTNOTE, HEADLINE, Kind, PAD_X, SUBHEAD, TITLE, badge, button, caption, danger, group};
use crate::model::age;
use crate::{SourceStatus, State};

pub fn sheet(s: &State, cx: &mut Cx<State>, now: i64) -> El {
    let dark = cx.system_dark();
    let t = rune::tok::theme(dark);
    let [top, _, bottom, _] = cx.safe_area();
    let (_, win_h) = cx.window_size();
    let keyboard = cx.keyboard_inset();
    let Some(form) = &s.form else { return el() };

    let field = |edit: &TextEdit, key: &str, label: &str, secret: bool, lens: Box<dyn for<'a> Fn(&'a mut State) -> Option<&'a mut TextEdit>>| {
        let mut f = text_input(edit, BODY)
            .key(key)
            .label(label)
            .placeholder(label, t.text_secondary)
            .color(t.text)
            .w_full()
            .single_line()
            .h(44.0)
            .px(12.0)
            .align_y(Align::Center)
            .radius(10.0)
            .fill(t.card)
            .border(1.0, t.card_border)
            .on_edit_opt(move |s: &mut State| lens(s));
        if secret {
            f = f.secure();
        }
        f
    };

    let mut body = col()
        .w_full()
        .px(PAD_X)
        .pb(24.0 + keyboard)
        .gap(8.0)
        .child(caption("Languages", &t))
        .child(field(
            &form.langs,
            "langs",
            "Languages (en, es…; empty for all)",
            false,
            Box::new(|s| s.form.as_mut().map(|f| &mut f.langs)),
        ));

    for src in &s.net.sources {
        let id = src.id();
        let enabled = s.library.settings.enabled(id);
        let status = match s.status.get(&id) {
            _ if !enabled => ("Off".to_string(), false),
            Some(SourceStatus::Loading) => ("Refreshing…".into(), false),
            Some(SourceStatus::Failed(e)) => (e.clone(), true),
            Some(SourceStatus::Ok { count, signed_in, note }) => {
                let mut s = format!("{count} updates · {}", if *signed_in { "signed in" } else { "public feed" });
                if let Some(n) = note {
                    s = format!("{s} · {n}");
                }
                (s, false)
            }
            Some(SourceStatus::Idle) | None => match s.library.fetched_at.get(&id) {
                Some(&at) => (format!("Fetched {}", if now - at < 60 { "just now".into() } else { format!("{} ago", age(now, at)) }), false),
                None => ("Not fetched yet".into(), false),
            },
        };

        let toggle = el()
            .key(format!("enable-{id}"))
            .role("switch")
            .label(format!("Fetch {}", id.name()))
            .checked(enabled)
            .h(32.0)
            .px(14.0)
            .radius(16.0)
            .center()
            .fill(if enabled { super::accent(dark) } else { t.control_off })
            .on_press(move |s: &mut State| s.toggle_source(id))
            .child(text(if enabled { "On" } else { "Off" }).font(HEADLINE).color(if enabled { rune::oklch(0.99, 0.0, 0.0) } else { t.text }));

        let mut card = col()
            .w_full()
            .padding(14.0)
            .gap(8.0)
            .child(
                row().w_full().gap(10.0).items_center()
                    .child(badge(id, dark))
                    .child(text(id.name()).font(HEADLINE).color(t.text))
                    .child(spacer())
                    .child(toggle),
            )
            .child(text(status.0).key(format!("status-{id}")).font(FOOTNOTE).color(if status.1 { danger(dark) } else { t.text_secondary }).wrap());

        let fields = src.account_fields();
        if !fields.is_empty() {
            card = card.child(text(src.account_help()).font(FOOTNOTE).color(t.text_secondary).wrap());
            if form.loaded.contains(&id) {
                for f in fields {
                    let k = f.key;
                    let edit = &form.fields[&(id, k)];
                    card = card.child(field(
                        edit,
                        &format!("{id}-{k}"),
                        f.label,
                        f.secret,
                        Box::new(move |s| s.form.as_mut().and_then(|form| form.fields.get_mut(&(id, k)))),
                    ));
                }
                card = card.child(
                    button(&format!("save-{id}"), format!("Save {} account", id.name()), Kind::Plain, &t, dark)
                        .on_press(move |s: &mut State| s.save_account(id)),
                );
            } else {
                card = card.child(text("Reading Keychain…").font(FOOTNOTE).color(t.text_secondary));
            }
        }
        body = body.child(el().h(8.0)).child(group().child(card));
    }

    if let Some(msg) = &form.message {
        body = body.child(text(msg.clone()).key("settings-message").font(SUBHEAD).color(t.text_secondary).wrap().pt(8.0));
    }
    body = body.child(el().h(8.0)).child(
        button("refresh-now", "Refresh now", Kind::Primary, &t, dark).on_press(|s: &mut State, _: &mut Tx| {
            s.close_sheet();
            s.refresh();
        }),
    );

    let header = row()
        .w_full()
        .px(PAD_X)
        .pt(8.0)
        .pb(8.0)
        .items_center()
        .child(text("Settings").role("heading").font(TITLE).color(t.text))
        .child(spacer())
        .child(
            el().key("settings-done")
                .role("button")
                .label("Done")
                // Focus lands here when the sheet opens, not in a field (no surprise keyboard).
                .autofocus()
                .h(44.0)
                .px(8.0)
                .center()
                .on_press(|s: &mut State| s.close_sheet())
                .child(text("Done").font(HEADLINE).color(super::accent(dark))),
        );

    let content = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(col().key("settings-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body));

    super::sheet("settings", Some((win_h - top - 12.0).max(300.0)), bottom, &t, content)
}
