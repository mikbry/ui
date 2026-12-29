#![cfg(target_arch = "wasm32")]
//! The Calendar's layout with the library's own styles only: no utility classes.
//!
//! `wasm-pack test --headless --chrome crates/web`.

use mikui_core::components::{Calendar, View};
use mikui_core::headless::{CalendarDate, CalendarRange};
use mikui_web::prelude::*;
use mikui_web::DEFAULT_COMPONENT_CSS;
use wasm_bindgen_test::*;
use web_sys::wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

fn all(root: &Element, selector: &str) -> Vec<HtmlElement> {
    let found = root.query_selector_all(selector).unwrap();
    (0..found.length())
        .filter_map(|index| found.get(index)?.dyn_into().ok())
        .collect()
}

/// Each element stands after the one before it, at the same height.
fn assert_row(elements: &[HtmlElement], what: &str) {
    for pair in elements.windows(2) {
        let [a, b] = [&pair[0], &pair[1]].map(|e| e.get_bounding_client_rect());
        assert!((a.y() - b.y()).abs() < 1.5, "{what}: {} {}", a.y(), b.y());
        assert!(a.right() <= b.x() + 0.5, "{what}: {} {}", a.right(), b.x());
    }
}

#[wasm_bindgen_test]
fn header_weekdays_and_days_are_rows_without_utility_classes() {
    let document = document();
    let body = document.body().unwrap();
    let style = document.create_element("style").unwrap();
    style.set_text_content(Some(DEFAULT_COMPONENT_CSS));
    body.append_child(&style).unwrap();
    let host = document.create_element("div").unwrap();
    host.set_id("app");
    body.append_child(&host).unwrap();
    let date = |year, month, day| CalendarDate::new(year, month, day).unwrap();
    let years = CalendarRange::new(date(2000, 1, 1), date(2026, 12, 31)).unwrap();
    let day = date(2026, 12, 21);
    let mount = Mikui::new()
        .unwrap()
        .child(
            Calendar::new(day)
                .caption_dropdown(years)
                .week_numbers(true)
                .bordered(true)
                .preset("Today", day)
                .preset("Also today", day),
        )
        .mount()
        .unwrap();

    let calendar = host
        .query_selector("[data-slot=calendar]")
        .unwrap()
        .unwrap();
    let width = calendar.get_bounding_client_rect().width();
    // Eight cells of 28 px, the padding and the border.
    assert_eq!(width, 242.0);
    let header = all(
        &calendar,
        "[data-slot=calendar-previous-month], .calendar-pickers, [data-slot=calendar-next-month]",
    );
    assert_eq!(header.len(), 3);
    let middles: Vec<_> = header
        .iter()
        .map(|e| {
            let rect = e.get_bounding_client_rect();
            rect.y() + rect.height() / 2.0
        })
        .collect();
    assert!(
        middles.iter().all(|y| (y - middles[0]).abs() < 0.5),
        "{middles:?}"
    );
    assert_row(
        &all(&calendar, "[data-slot$=-picker]"),
        "month and year pickers",
    );
    let weekdays = all(&calendar, "[data-slot=calendar-weekday]");
    assert_eq!(weekdays.len(), 7);
    assert_row(&weekdays, "weekdays");
    let weeks = all(&calendar, "[data-slot=calendar-week]:not([hidden])");
    assert_eq!(weeks.len(), 5);
    for week in &weeks {
        let days = all(week, "[data-slot=calendar-day]");
        assert_eq!(days.len(), 7);
        assert_row(&days, "days");
    }
    assert_row(&all(&calendar, "[data-slot=calendar-preset]"), "presets");
    drop(mount);
    style.remove();
    host.remove();
}

#[wasm_bindgen_test]
fn an_empty_cell_is_hidden_from_assistive_tools_until_it_holds_a_day() {
    let body = document().body().unwrap();
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    body.append_child(&host).unwrap();
    let date = |year, month, day| CalendarDate::new(year, month, day).unwrap();
    let years = CalendarRange::new(date(2000, 1, 1), date(2026, 12, 31)).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(Calendar::new(date(2026, 12, 21)).caption_dropdown(years))
        .mount()
        .unwrap();

    let marked = || {
        let days = all(&host, "[data-slot=calendar-day]");
        for day in &days {
            assert_eq!(
                day.get_attribute("aria-hidden").is_some(),
                day.class_list().contains("calendar-blank"),
                "{}",
                day.outer_html()
            );
        }
        days.iter()
            .filter(|day| day.has_attribute("aria-hidden"))
            .count()
    };
    let in_december = marked();
    all(&host, "[data-slot=calendar-previous-month]")[0].click();
    assert_ne!(marked(), in_december);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn a_preset_outside_the_calendar_sets_its_date() {
    let body = document().body().unwrap();
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    body.append_child(&host).unwrap();
    let date = |year, month, day| CalendarDate::new(year, month, day).unwrap();
    let mut calendar = Calendar::new(date(2026, 12, 21)).preset("Later", date(2027, 2, 3));
    let presets = calendar.preset_row();
    let mount = Mikui::new()
        .unwrap()
        .child(View::new().child(calendar).child(presets))
        .mount()
        .unwrap();

    let root = host
        .query_selector("[data-slot=calendar]")
        .unwrap()
        .unwrap();
    let preset = all(&host, "[data-slot=calendar-preset]")[0].clone();
    assert!(!root.contains(Some(&preset)), "the row stands outside");
    assert!(all(&root, "[data-day='2027-02-03']").is_empty());
    preset.click();
    let day = all(&root, "[data-day='2027-02-03']");
    assert_eq!(day.len(), 1);
    assert_eq!(
        day[0].get_attribute("aria-pressed").as_deref(),
        Some("true")
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn a_detached_preset_row_wraps_without_utility_classes() {
    let body = document().body().unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(DEFAULT_COMPONENT_CSS));
    body.append_child(&style).unwrap();
    let host = document().create_element("div").unwrap();
    host.set_attribute("style", "width: 300px").unwrap();
    host.set_id("app");
    body.append_child(&host).unwrap();
    let day = CalendarDate::new(2026, 12, 21).unwrap();
    let mut calendar = (0..8).fold(Calendar::new(day), |calendar, at| {
        calendar.preset(format!("Preset {at}"), day)
    });
    let presets = calendar.preset_row();
    let mount = Mikui::new()
        .unwrap()
        .child(presets)
        .child(calendar)
        .mount()
        .unwrap();

    let buttons = all(&host, "[data-slot=calendar-preset]");
    assert_row(&buttons[..2], "presets");
    let [first, last] = [&buttons[0], &buttons[7]].map(|b| b.get_bounding_client_rect());
    assert!(last.y() > first.bottom(), "the row wraps");
    let row = all(&host, ".calendar-presets")[0].get_bounding_client_rect();
    let around = host.get_bounding_client_rect();
    assert_eq!(row.width(), around.width());
    drop(mount);
    style.remove();
    host.remove();
}
