//! Headless UI tests: Rune's `Runtime` runs the real layout engine and input handling on a
//! virtual clock, with no window, GPU, simulator or device.

use super::*;
use crate::view::{MAX_W, ROW_H};
use rune::{Env, Runtime, TouchPhase};

const PAD: (f32, f32) = (1024.0, 1366.0); // iPad Pro 12.9" / 13" portrait, in points
const DT: f64 = 1.0 / 60.0;

fn phone() -> Runtime<State> {
    // iPhone 16 Pro-ish insets: Dynamic Island on top, home indicator at the bottom.
    let mut rt = Runtime::new(State::default(), view::view, PHONE_SIZE, Env::new(true, 3.0));
    rt.set_safe_area([59.0, 0.0, 34.0, 0.0]);
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("`{key}` is not on screen")).0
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

#[test]
fn shows_the_title_below_the_safe_area_and_only_builds_visible_rows() {
    let rt = phone();
    let title = rect(&rt, "title");
    assert!(title[1] >= 59.0, "title clears the Dynamic Island: {title:?}");
    assert!(rt.find("row-0").is_some(), "first row is on screen");
    assert!(rt.find(&format!("row-{}", ITEM_COUNT - 1)).is_none(), "the last row is not built until scrolled to");
}

#[test]
fn tapping_a_row_selects_it() {
    let mut rt = phone();
    let (x, y) = rt.find("row-2").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(DT);
    assert_eq!(rt.state.selected, Some(2));
}

#[test]
fn a_touch_swipe_scrolls_the_list() {
    let mut rt = phone();
    assert_eq!(scroll_y(&rt), 0.0);
    swipe(&mut rt, 700.0, 300.0);
    for _ in 0..120 {
        rt.frame(DT);
    }
    let y = scroll_y(&rt);
    assert!(y > 300.0, "list scrolled by roughly the swipe distance (plus momentum): {y}");
    assert_eq!(rt.state.selected, None, "a swipe is not a tap");
}

#[test]
fn the_list_scrolls_to_the_end() {
    let mut rt = phone();
    let (_, max_y) = rt.scroll_max_f64("list").unwrap();
    let rows = ITEM_COUNT as f64 * f64::from(ROW_H);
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
    let last = rect(&rt, &format!("row-{}", ITEM_COUNT - 1));
    let bottom = last[1] + last[3];
    assert!(bottom <= PHONE_SIZE.1 - 34.0 + 0.5, "last row ends above the home indicator: {last:?}");
}

#[test]
fn rows_stay_readable_width_on_ipad() {
    let mut rt = Runtime::new(State::default(), view::view, PAD, Env::new(false, 2.0));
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
