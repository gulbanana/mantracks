//! Headless UI tests: Rune's `Runtime` runs the real layout engine and input handling on a
//! virtual clock, with no window, GPU, simulator or device. Sources are fakes or recorded
//! fixtures (`demo`); nothing touches the network, the Keychain or the saved library.

use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::model::{Release, SourceId};
use crate::sources::{AccountField, FetchCx, Fetched, Source};
use crate::ui::MAX_W;
use crate::view::ROW_H;
use rune::{Env, Runtime, TouchPhase};

const PAD: (f32, f32) = (1024.0, 1366.0); // iPad Pro 12.9" / 13" portrait, in points
const DT: f64 = 1.0 / 60.0;

fn runtime(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(state, view::view, size, Env::new(true, 3.0));
    rt.poll = Some(|s, _, _| s.poll());
    rt.set_wall_time(std::time::SystemTime::now());
    rt
}

fn phone_with(state: State) -> Runtime<State> {
    // iPhone 16 Pro-ish insets: Dynamic Island on top, home indicator at the bottom.
    let mut rt = runtime(state, PHONE_SIZE);
    rt.set_safe_area([59.0, 0.0, 34.0, 0.0]);
    rt.frame(0.0);
    rt
}

fn phone() -> Runtime<State> {
    phone_with(demo::demo_state())
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("`{key}` is not on screen")).0
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    // Sheets and list changes animate in on springs; tap where things land.
    rt.settle_all();
    rt.frame(DT);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("`{key}` is not on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(DT);
}

fn scroll_y(rt: &Runtime<State>) -> f64 {
    rt.scroll_offset_f64("list").expect("list is a scroll viewport").1
}

/// A one-finger swipe from `y0` to `y1` at the horizontal centre, 8 moves at 60 Hz.
fn swipe(rt: &mut Runtime<State>, y0: f32, y1: f32) {
    let x = PHONE_SIZE.0 / 2.0;
    let mut t = 0.0;
    rt.touch(1, TouchPhase::Started, x, y0, t);
    for step in 1..=8 {
        t += DT;
        rt.touch(1, TouchPhase::Moved, x, y0 + (y1 - y0) * step as f32 / 8.0, t);
        rt.frame(DT);
    }
    rt.touch(1, TouchPhase::Ended, x, y1, t);
    rt.frame(DT);
}

/// Frames until worker threads have reported back (real time: they are real threads).
fn wait_for(rt: &mut Runtime<State>, done: impl Fn(&State) -> bool) {
    for _ in 0..200 {
        rt.frame(DT);
        if done(&rt.state) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let form = rt.state.form.as_ref().map(|f| (f.loaded.clone(), f.message.clone()));
    panic!("timed out waiting for background work: status {:?}, form {form:?}, sheet {:?}", rt.state.status, rt.state.sheet);
}

#[test]
fn shows_the_title_below_the_safe_area_and_unread_entries() {
    let rt = phone();
    let title = rect(&rt, "title");
    assert!(title[1] >= 59.0, "title clears the Dynamic Island: {title:?}");
    assert!(rt.find("row-0").is_some(), "first row is on screen");
    assert!(rt.state.visible.iter().all(|&i| !rt.state.feed.entries[i].read), "unread filter is on by default");
    assert_eq!(rt.state.visible.len(), rt.state.feed.unread());
}

#[test]
fn the_check_marks_an_entry_read_and_the_unread_list_drops_it() {
    let mut rt = phone();
    let before = rt.state.visible.len();
    let key = rt.state.feed.entries[rt.state.visible[0]].key.clone();
    tap(&mut rt, "check-0");
    assert!(rt.state.feed.entry(&key).unwrap().read);
    assert_eq!(rt.state.visible.len(), before - 1);

    tap(&mut rt, "filter-all");
    assert!(!rt.state.library.settings.unread_only);
    let i = rt.state.visible.iter().position(|&i| rt.state.feed.entries[i].key == key).unwrap();
    tap(&mut rt, &format!("check-{i}"));
    assert!(!rt.state.feed.entry(&key).unwrap().read, "tapping again marks it unread");
}

#[test]
fn tapping_a_row_marks_it_read() {
    let mut rt = phone();
    let key = rt.state.feed.entries[rt.state.visible[0]].key.clone();
    tap(&mut rt, "row-0");
    assert!(rt.state.feed.entry(&key).unwrap().read);
}

#[test]
fn mark_all_read_empties_the_unread_list() {
    let mut rt = phone();
    tap(&mut rt, "mark-all");
    assert!(rt.state.visible.is_empty());
    assert_eq!(rt.state.feed.unread(), 0);
    rt.frame(DT);
    assert!(rt.find("empty").is_some(), "shows the caught-up state");
}

#[test]
fn the_detail_sheet_lists_every_source_of_a_merged_chapter() {
    let mut rt = phone();
    let i = rt.state.visible.iter().position(|&i| rt.state.feed.entries[i].releases.len() > 1).expect("demo has a merged entry");
    tap(&mut rt, &format!("more-{i}"));
    assert!(matches!(rt.state.sheet, Some(Sheet::Entry(_))));
    rt.frame(DT);
    assert!(rt.find("open-0").is_some() && rt.find("open-1").is_some(), "one link per source");
    tap(&mut rt, "toggle-read");
    let Some(Sheet::Entry(key)) = rt.state.sheet.clone() else { panic!("sheet stays open") };
    assert!(rt.state.feed.entry(&key).unwrap().read);
}

#[test]
fn merging_two_titles_by_tapping_and_splitting_them_again() {
    let mut rt = phone();
    let groups = rt.state.feed.groups.len();
    let (a, b) = (rt.state.feed.entries[rt.state.visible[0]].key.clone(), rt.state.feed.entries[rt.state.visible[1]].key.clone());
    assert_ne!(rt.state.feed.entry(&a).unwrap().group, rt.state.feed.entry(&b).unwrap().group, "demo rows 0 and 1 are different titles");

    tap(&mut rt, "more-0");
    tap(&mut rt, "merge");
    assert!(rt.state.merging.is_some() && rt.state.sheet.is_none());
    rt.frame(DT);
    assert!(rt.find("merge-banner").is_some());
    tap(&mut rt, "row-1");
    assert_eq!(rt.state.feed.groups.len(), groups - 1);
    assert!(rt.state.merging.is_none());
    assert!(!rt.state.feed.entries.iter().any(|e| e.key == b && e.read), "merging doesn't open or read the row");

    // Split the merged title back apart from its sheet.
    let i = rt.state.visible.iter().position(|&i| rt.state.feed.groups[rt.state.feed.entries[i].group].members.len() > 1).unwrap();
    tap(&mut rt, &format!("more-{i}"));
    tap(&mut rt, "split-1");
    assert_eq!(rt.state.feed.groups.len(), groups);
}

struct Fake;

impl Source for Fake {
    fn id(&self) -> SourceId {
        SourceId::MangaDex
    }
    fn homepage(&self) -> &'static str {
        "https://example.com"
    }
    fn account_fields(&self) -> &'static [AccountField] {
        &[AccountField { key: "token", label: "Token", secret: true }]
    }
    fn fetch(&self, cx: &FetchCx) -> sources::Result<Fetched> {
        let signed_in = cx.account.is_some_and(|a| a.get("token").is_some_and(|t| t == "sesame"));
        let releases = (1..=3)
            .map(|n| Release {
                source: SourceId::MangaDex,
                id: format!("c{n}"),
                series_id: "s".into(),
                series_title: "Fake Series".into(),
                alt_titles: vec![],
                chapter: Some(n.to_string()),
                volume: None,
                title: None,
                lang: Some("en".into()),
                group: None,
                url: format!("https://example.com/c{n}"),
                series_url: None,
                published: model::now_unix() - 600 * n,
                personal: signed_in,
                read_at_source: signed_in.then_some(n == 3),
                links: vec![],
            })
            .collect();
        Ok(Fetched { releases, signed_in, note: None })
    }
}

#[test]
fn refresh_fetches_sources_in_the_background() {
    let mut rt = phone_with(State::new(library::Library::default(), sync::Net::new(vec![Arc::new(Fake)], None)));
    assert!(rt.find("empty").is_some());
    tap(&mut rt, "refresh");
    assert!(rt.state.refreshing());
    wait_for(&mut rt, |s| !s.refreshing());
    assert_eq!(rt.state.feed.entries.len(), 3);
    assert_eq!(rt.state.status[&SourceId::MangaDex], SourceStatus::Ok { count: 3, signed_in: false, note: None });
    rt.frame(DT);
    assert!(rt.find("row-2").is_some());
}

#[test]
fn saving_an_account_in_settings_signs_the_source_in() {
    let mut rt = phone_with(State::new(library::Library::default(), sync::Net::new(vec![Arc::new(Fake)], None)));
    tap(&mut rt, "settings");
    wait_for(&mut rt, |s| s.form.as_ref().is_some_and(|f| f.loaded.contains(&SourceId::MangaDex)));
    rt.update(|s, _| {
        *s.form.as_mut().unwrap().fields.get_mut(&(SourceId::MangaDex, "token")).unwrap() = rune::TextEdit::new("sesame");
    });
    rt.frame(DT);
    tap(&mut rt, "save-mangadex");
    wait_for(&mut rt, |s| s.form.as_ref().and_then(|f| f.message.as_deref()) == Some("MangaDex account saved"));
    assert_eq!(secrets::load(SourceId::MangaDex).unwrap().unwrap()["token"], "sesame");

    tap(&mut rt, "settings-done");
    assert!(rt.state.sheet.is_none());
    tap(&mut rt, "refresh");
    wait_for(&mut rt, |s| !s.refreshing());
    assert!(matches!(rt.state.status[&SourceId::MangaDex], SourceStatus::Ok { signed_in: true, .. }));
    assert_eq!(rt.state.feed.unread(), 2, "the source's own read marker applies");
    secrets::save(SourceId::MangaDex, &Default::default()).unwrap();
}

/// `n` unread chapters of `n` different titles.
fn long_feed(n: usize) -> State {
    let now = model::now_unix();
    let releases = (0..n)
        .map(|i| Release {
            source: SourceId::Dynasty,
            id: format!("c{i}"),
            series_id: format!("s{i}"),
            series_title: format!("Series number {i}"),
            alt_titles: vec![],
            chapter: Some("1".into()),
            volume: None,
            title: None,
            lang: None,
            group: None,
            url: format!("https://example.com/c{i}"),
            series_url: None,
            published: now - 60 * i as i64,
            personal: false,
            read_at_source: None,
            links: vec![],
        })
        .collect();
    let mut lib = library::Library::default();
    lib.ingest(releases, now);
    State::new(lib, sync::Net::offline())
}

#[test]
fn a_touch_swipe_scrolls_the_list_and_only_builds_visible_rows() {
    let mut rt = phone_with(long_feed(200));
    assert!(rt.find("row-199").is_none(), "the last row is not built until scrolled to");
    assert_eq!(scroll_y(&rt), 0.0);
    swipe(&mut rt, 700.0, 300.0);
    for _ in 0..120 {
        rt.frame(DT);
    }
    let y = scroll_y(&rt);
    assert!(y > 300.0, "list scrolled by roughly the swipe distance (plus momentum): {y}");
    assert!(rt.state.visible.iter().all(|&i| !rt.state.feed.entries[i].read), "a swipe is not a tap");
}

#[test]
fn the_list_scrolls_to_the_end() {
    let mut rt = phone_with(long_feed(60));
    let (_, max_y) = rt.scroll_max_f64("list").unwrap();
    let rows = 60.0 * f64::from(ROW_H);
    assert!(max_y > rows - f64::from(PHONE_SIZE.1), "scroll range covers every row: {max_y}");
    while scroll_y(&rt) < max_y - 1.0 {
        let before = scroll_y(&rt);
        swipe(&mut rt, 800.0, 100.0);
        for _ in 0..30 {
            rt.frame(DT);
        }
        assert!(scroll_y(&rt) > before, "each swipe makes progress");
    }
    for _ in 0..120 {
        rt.frame(DT);
    }
    let last = rect(&rt, "row-59");
    assert!(last[1] + last[3] <= PHONE_SIZE.1 - 34.0 + 0.5, "last row ends above the home indicator: {last:?}");
}

#[test]
fn rows_stay_readable_width_on_ipad() {
    let mut rt = runtime(demo::demo_state(), PAD);
    rt.set_safe_area([24.0, 0.0, 20.0, 0.0]);
    rt.frame(0.0);
    let row = rect(&rt, "row-0");
    assert!((row[2] - MAX_W).abs() < 0.5, "row width is capped: {row:?}");
    let centre = row[0] + row[2] / 2.0;
    assert!((centre - PAD.0 / 2.0).abs() < 0.5, "and centred: {row:?}");
}

#[test]
fn rotating_to_landscape_respects_side_insets() {
    let mut rt = phone();
    rt.set_viewport((PHONE_SIZE.1, PHONE_SIZE.0), 3.0);
    rt.set_safe_area([0.0, 59.0, 21.0, 59.0]);
    rt.frame(DT);
    rt.settle_all(); // layout springs to the new size; measure where it lands
    rt.frame(DT);
    let row = rect(&rt, "row-0");
    assert!(row[0] >= 59.0 - 0.5, "row clears the left notch: {row:?}");
    assert!(row[0] + row[2] <= PHONE_SIZE.1 - 59.0 + 0.5, "and the right one: {row:?}");
    assert!((row[2] - MAX_W).abs() < 0.5, "while using the full capped width between them: {row:?}");
}

