use super::*;
use mikui_style::measured::shadcn_nova::{select_list as list, select_trigger};
use serde_json::Value;

const MEASURED: &str = include_str!(
    "../../../../../../examples/shadcn-parity/measured/shadcn-nova/select-positions.json"
);

fn row() -> f32 {
    let padding = list::item_padding(false);
    padding.top + list::ITEM_LINE_HEIGHT + padding.bottom
}

fn heading() -> f32 {
    list::HEADING_PADDING.top + list::HEADING_LINE_HEIGHT + list::HEADING_PADDING.bottom
}

/// The height of the measured page's two lists and the top of the text of the
/// items at `first`, `middle` and `last`.
fn list_of(name: &str) -> (f32, [f32; 3]) {
    let group = list::GROUP_PADDING.top + list::GROUP_PADDING.bottom;
    let start = list::GROUP_PADDING.top + list::item_padding(false).top;
    if name == "long" {
        let at = |index: usize| start + index as f32 * row();
        return (group + 40. * row(), [at(0), at(20), at(39)]);
    }
    let separator =
        list::SEPARATOR_MARGIN.top + list::SEPARATOR_HEIGHT + list::SEPARATOR_MARGIN.bottom;
    let first = group + heading() + 3. * row();
    let second = first + separator;
    (
        second + group + heading() + 2. * row(),
        [
            start + heading(),
            start + heading() + 2. * row(),
            second + start + heading() + row(),
        ],
    )
}

fn bounds(value: &Value) -> Bounds {
    let at = |key: &str| value[key].as_f64().expect("a number") as f32;
    Bounds {
        x: at("x"),
        y: at("y"),
        width: at("width"),
        height: at("height"),
    }
}

#[test]
fn every_measured_case_is_placed_within_half_a_point() {
    let data: Value = serde_json::from_str(MEASURED).expect("the measured positions");
    let cases = data["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 224);
    let mut failed = Vec::new();
    for case in cases {
        let name = |key: &str| case[key].as_str().expect("a name");
        let (content, texts) = list_of(name("list"));
        let trigger = bounds(&case["trigger"]);
        let panel = bounds(&case["panel"]);
        let at = ["first", "middle", "last"]
            .iter()
            .position(|at| *at == name("chosen"));
        let scrolled = |key: &str| case["scroll"][key].as_f64().expect("a scroll") as f32;
        let scroll = scrolled("panel") + scrolled("list");
        // With no choice the list aligns with its first item, which the page
        // does not mark as selected.
        let top = texts[at.unwrap_or(0)];
        let measured = (!case["text"].is_null()).then(|| bounds(&case["text"]));
        let rtl = name("dir") == "rtl";
        let padding = list::item_padding(rtl);
        let text = Bounds {
            x: measured.map_or(padding.left + list::GROUP_PADDING.left, |text| {
                text.x - panel.x
            }),
            y: top,
            width: measured.map_or(
                panel.width - padding.left - padding.right - 2. * list::GROUP_PADDING.left,
                |text| text.width,
            ),
            height: list::ITEM_LINE_HEIGHT,
        };
        if let Some(measured) = measured {
            let derived = measured.y - panel.y + scroll;
            assert!((derived - top).abs() <= 0.5, "text top of {case}: {top}");
        }
        assert_eq!(
            trigger.height,
            select_trigger::root_height(select_trigger::Size::Default)
        );
        let viewport = |key: &str| case["viewport"][key].as_f64().expect("a size") as f32;
        let placed = place_list(&ListInput {
            viewport: Bounds {
                x: 0.,
                y: 0.,
                width: viewport("width"),
                height: viewport("height"),
            },
            trigger,
            value: Some(bounds(&case["value"])),
            text: Some(text),
            width: trigger.width.max(list::PANEL_MIN_WIDTH),
            content_height: content,
            rtl,
            align_item: name("align") == "true",
        });
        // A plain list reveals the chosen item only; there is none to reveal
        // without a choice.
        let shown = if at.is_none() && name("align") == "false" {
            0.
        } else {
            placed.scroll
        };
        let side = match placed.side {
            ListSide::Bottom => "bottom",
            ListSide::Top => "top",
            ListSide::Aligned(_) => "none",
        };
        let off = |a: f32, b: f32| (a - b).abs() > 0.5;
        let r = placed.rect;
        if off(r.x, panel.x)
            || off(r.y, panel.y)
            || off(r.width, panel.width)
            || off(r.height, panel.height)
            || off(shown, scroll)
            || side != name("side")
        {
            failed.push(format!(
                "{} {} align={} {} {}: got ({}, {}, {}, {}) scroll {shown} {side}, \
                 measured ({}, {}, {}, {}) scroll {scroll} {}",
                name("list"),
                name("chosen"),
                name("align"),
                name("place"),
                name("dir"),
                r.x,
                r.y,
                r.width,
                r.height,
                panel.x,
                panel.y,
                panel.width,
                panel.height,
                name("side"),
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {}:\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}

fn input(trigger_y: f32, item: usize) -> ListInput {
    ListInput {
        viewport: Bounds {
            x: 0.,
            y: 0.,
            width: 1280.,
            height: 800.,
        },
        trigger: Bounds {
            x: 544.,
            y: trigger_y,
            width: 192.,
            height: 32.,
        },
        value: Some(Bounds {
            x: 555.,
            y: trigger_y + 6.,
            width: 150.,
            height: 20.,
        }),
        text: Some(Bounds {
            x: 10.,
            y: list_of("long").1[item],
            width: 146.,
            height: 20.,
        }),
        width: 192.,
        content_height: list_of("long").0,
        rtl: false,
        align_item: true,
    }
}

#[test]
fn an_aligned_list_grows_while_it_is_scrolled_until_it_is_at_its_highest() {
    // Held at the top: it has nothing left to consume towards its end.
    let high = input(40., 1);
    let placed = place_list(&high);
    assert_eq!(placed.side, ListSide::Aligned(ListHold::Top));
    assert_eq!(placed.scroll, high.content_height - placed.rect.height);
    let back = scroll_list(&high, placed, 0.);
    assert_eq!(back.rect.height, placed.max_height);
    assert_eq!(back.rect.y, placed.rect.y);

    // Held at the bottom: it grows upwards and its content waits at the start.
    let low = input(600., 0);
    let placed = place_list(&low);
    assert_eq!(placed.side, ListSide::Aligned(ListHold::Bottom));
    let bottom = placed.rect.y + placed.rect.height;
    let grown = scroll_list(&low, placed, 30.);
    assert_eq!(grown.rect.height, placed.rect.height + 30.);
    assert_eq!(grown.scroll, 0.);
    assert_eq!(grown.rect.y + grown.rect.height, bottom);
    let full = scroll_list(&low, grown, 1_000.);
    assert_eq!(full.rect.height, full.max_height);
    assert_eq!(full.rect.y + full.rect.height, bottom);
    // At its highest the content moves and the list stays.
    let scrolled = scroll_list(&low, full, 100.);
    assert_eq!(scrolled.rect, full.rect);
    assert_eq!(scrolled.scroll, 100.);
}

#[test]
fn the_window_and_the_touch_rule_hold_the_list() {
    // A window that starts elsewhere moves the list with it.
    let base = input(384., 1);
    let moved = |b: Bounds| Bounds {
        x: b.x + 7.,
        y: b.y + 11.,
        ..b
    };
    let other = ListInput {
        viewport: moved(base.viewport),
        trigger: moved(base.trigger),
        value: base.value.map(moved),
        ..base
    };
    assert_eq!(place_list(&other).rect, moved(place_list(&base).rect));
    let touch = ListInput {
        align_item: false,
        ..base
    };
    assert_eq!(place_list(&touch).side, ListSide::Bottom);
    assert_eq!(place_list(&touch).origin.1, -GAP);
}
