//! The `Slider` as elements in a tree: what a new run of its view keeps, what
//! each element says, and what `Field` adds.

mod common;

use common::{assert_untouched, marks, Screen};
use mikui_core::components::{
    set_field_errors, slider,
    view_input::{ViewEvent, ViewInput},
    Field, RangeSlider, Slider, SliderOrientation, View,
};
use mikui_runtime::{
    tree_access_semantics, view_geometry::ElementAttributes, AccessRole, AppTree, NodeId,
};

fn root(tree: &AppTree) -> NodeId {
    tree.get(tree.root()).unwrap().children[0]
}

fn attr(tree: &AppTree, id: NodeId, key: &str) -> Option<String> {
    let attributes = tree.presentation::<ElementAttributes>(id)?;
    let mut found = attributes.0.iter().filter(|(name, _)| *name == key);
    found.next().map(|(_, value)| value.clone())
}

/// The first node below the root that has a slider of its own thumbs.
fn slider_root(tree: &AppTree) -> NodeId {
    common::below(tree, tree.root())
        .into_iter()
        .find(|&id| {
            slider::read(tree, id)
                .is_some_and(|found| found.thumbs.iter().all(|&thumb| thumb != id))
                && attr(tree, id, "data-slot").as_deref() == Some("slider")
        })
        .expect("a slider")
}

fn values(screen: &Screen) -> Vec<f32> {
    let tree = screen.live.borrow();
    slider::read(&tree, slider_root(&tree)).unwrap().values
}

fn set(screen: &Screen, thumb: usize, value: f32) {
    let mut tree = screen.live.borrow_mut();
    let found = slider::read(&tree, slider_root(&tree)).unwrap();
    slider::set_value(&mut tree, found.thumbs[thumb], value);
}

fn make(values: &'static [f32]) -> Slider {
    Slider::new()
        .max(100.0)
        .step(1.0)
        .values(values.iter().copied())
}

#[test]
fn a_set_value_survives_a_run_of_the_view_that_changes_nothing() {
    for (start, after) in [
        (&[20.0][..], &[70.0][..]),
        (&[20.0, 80.0, 90.0], &[70.0, 80.0, 90.0]),
    ] {
        let screen = Screen::new(make(start));
        set(&screen, 0, 70.0);
        let before = marks(&screen);
        screen.run(make(start)).unwrap();
        assert_eq!(values(&screen), after);
        assert_untouched(&screen, before);
    }
}

#[test]
fn a_new_start_value_is_not_taken_over_a_set_one() {
    let screen = Screen::new(make(&[20.0]));
    set(&screen, 0, 70.0);
    screen.run(make(&[40.0])).unwrap();
    assert_eq!(values(&screen), [70.0]);
    let screen = Screen::new(make(&[20.0, 80.0]));
    set(&screen, 1, 90.0);
    screen.run(make(&[30.0, 60.0])).unwrap();
    assert_eq!(values(&screen), [20.0, 90.0]);
}

#[test]
fn a_range_or_step_that_moves_snaps_the_values_again() {
    let screen = Screen::new(make(&[20.0, 80.0]));
    set(&screen, 0, 33.0);
    screen.run(make(&[20.0, 80.0]).max(50.0)).unwrap();
    assert_eq!(values(&screen), [33.0, 50.0]);
    screen.run(make(&[20.0, 80.0]).step(25.0)).unwrap();
    assert_eq!(values(&screen), [25.0, 50.0]);
}

#[test]
fn another_number_of_thumbs_takes_the_view_values() {
    let screen = Screen::new(make(&[20.0]));
    set(&screen, 0, 70.0);
    screen.run(make(&[10.0, 30.0])).unwrap();
    assert_eq!(values(&screen), [10.0, 30.0]);
    let tree = screen.live.borrow();
    let found = slider::read(&tree, slider_root(&tree)).unwrap();
    assert!(found.thumbs.iter().all(|&id| tree.get(id).is_some()));
}

#[test]
fn a_range_slider_keeps_its_values_and_its_output() {
    let make = || {
        RangeSlider::new("Price", [20.0, 80.0])
            .description(|[a, b]| format!("{a}, {b}"))
            .output_beside_title()
    };
    let screen = Screen::new(make());
    let shown = |screen: &Screen, text: &str| {
        let texts = common::texts(&screen.live.borrow());
        texts.iter().any(|(_, content)| content == text)
    };
    set(&screen, 0, 40.0);
    assert!(shown(&screen, "40, 80"));
    {
        let mut tree = screen.live.borrow_mut();
        let root = slider_root(&tree);
        let thumb = slider::read(&tree, root).unwrap().thumbs[1];
        let group = tree.get(root).unwrap().parent.unwrap();
        let down = ViewEvent::Key(thumb, "ArrowLeft");
        assert!(ViewInput::dispatch(&mut tree, group, down, 320.0));
    }
    assert!(shown(&screen, "40, 79"));
    let before = marks(&screen);
    screen.run(make()).unwrap();
    assert_eq!(values(&screen), [40.0, 79.0]);
    assert!(shown(&screen, "40, 79"));
    assert_untouched(&screen, before);
}

#[test]
fn the_root_is_a_group_and_each_thumb_a_named_slider() {
    let screen = Screen::new(
        Slider::new()
            .max(100.0)
            .step(1.0)
            .label("Volume")
            .thumb_labels(["Quiet"])
            .values([25.0, 50.0]),
    );
    let tree = screen.live.borrow();
    let root = slider_root(&tree);
    let access = |id| tree_access_semantics(&tree, tree.get(id).unwrap());
    assert_eq!(access(root).role, AccessRole::Group);
    assert_eq!(access(root).name.as_deref(), Some("Volume"));
    assert_eq!(attr(&tree, root, "role").as_deref(), Some("group"));
    let found = slider::read(&tree, root).unwrap();
    let expected = [
        ("Quiet", "25", "25 start range"),
        ("Volume", "50", "50 end range"),
    ];
    for (&thumb, (name, value, text)) in found.thumbs.iter().zip(expected) {
        let semantics = access(thumb);
        assert_eq!(semantics.role, AccessRole::Slider);
        assert_eq!(semantics.name.as_deref(), Some(name));
        assert!(semantics.focusable && !semantics.disabled);
        for (key, wanted) in [
            ("role", "slider"),
            ("aria-label", name),
            ("aria-valuenow", value),
            ("aria-valuetext", text),
            ("aria-valuemin", "0"),
            ("aria-valuemax", "100"),
            ("aria-orientation", "horizontal"),
            ("tabindex", "0"),
            ("data-slot", "slider-thumb"),
        ] {
            assert_eq!(attr(&tree, thumb, key).as_deref(), Some(wanted), "{key}");
        }
    }
}

#[test]
fn a_range_sliders_thumbs_are_limited_by_each_other() {
    let screen = Screen::new(RangeSlider::new("Price", [20.0, 80.0]));
    let tree = screen.live.borrow();
    let found = slider::read(&tree, slider_root(&tree)).unwrap();
    let [low, high] = found.thumbs[..] else {
        panic!("two thumbs")
    };
    assert_eq!(attr(&tree, low, "aria-label").unwrap(), "Price minimum");
    assert_eq!(attr(&tree, high, "aria-label").unwrap(), "Price maximum");
    assert_eq!(attr(&tree, low, "aria-valuemax").unwrap(), "80");
    assert_eq!(attr(&tree, high, "aria-valuemin").unwrap(), "20");
}

#[test]
fn a_disabled_slider_has_no_focus_stop_and_keeps_its_values() {
    let screen = Screen::new(make(&[20.0]).disabled(true));
    let mut tree = screen.live.borrow_mut();
    let root = slider_root(&tree);
    let thumb = slider::read(&tree, root).unwrap().thumbs[0];
    assert_eq!(attr(&tree, thumb, "tabindex").as_deref(), Some("-1"));
    assert!(!tree_access_semantics(&tree, tree.get(thumb).unwrap()).focusable);
    assert_eq!(attr(&tree, root, "data-disabled").as_deref(), Some(""));
    assert!(!ViewInput::interactive(&tree, thumb));
    let end = ViewEvent::Key(thumb, "End");
    assert!(!ViewInput::dispatch(&mut tree, root, end, 320.0));
    slider::set_value(&mut tree, root, 90.0);
    assert_eq!(slider::read(&tree, root).unwrap().values, [20.0]);
}

#[test]
fn shift_and_the_page_keys_move_the_large_step() {
    for (large, key, wanted) in [
        (None, "Shift+ArrowRight", 30.0),
        (None, "PageUp", 30.0),
        (Some(25.0), "Shift+ArrowUp", 45.0),
        (Some(25.0), "PageDown", 0.0),
    ] {
        let mut view = make(&[20.0]);
        if let Some(amount) = large {
            view = view.large_step(amount);
        }
        let screen = Screen::new(view);
        let mut tree = screen.live.borrow_mut();
        let root = slider_root(&tree);
        let thumb = slider::read(&tree, root).unwrap().thumbs[0];
        let event = ViewEvent::Key(thumb, key);
        assert!(ViewInput::dispatch(&mut tree, root, event, 320.0));
        assert_eq!(slider::read(&tree, root).unwrap().values, [wanted], "{key}");
    }
}

/// With `step="any"` a browser's increment can be smaller than the step.
#[test]
fn a_set_value_that_snaps_back_moves_one_step_its_way() {
    for (max, step, start, value, wanted) in [
        (100.0, 10.0, &[50.0][..], 51.0, 60.0),
        (100.0, 10.0, &[50.0], 49.0, 40.0),
        (100.0, 10.0, &[50.0], 50.0, 50.0),
        // The last interval is shorter than a step.
        (11.0, 4.0, &[11.0], 10.9, 8.0),
        // The neighbour holds the thumb.
        (100.0, 10.0, &[50.0, 50.0], 51.0, 50.0),
    ] {
        let screen = Screen::new(
            Slider::new()
                .max(max)
                .step(step)
                .values(start.iter().copied()),
        );
        let mut tree = screen.live.borrow_mut();
        let root = slider_root(&tree);
        let thumb = slider::read(&tree, root).unwrap().thumbs[0];
        let event = ViewEvent::Value(thumb, value);
        assert!(ViewInput::dispatch(&mut tree, root, event, 320.0));
        let values = slider::read(&tree, root).unwrap().values;
        assert_eq!(values[0], wanted, "{start:?} {value}");
    }
}

#[test]
fn a_hand_pushed_custom_node_is_read_and_changed_by_the_same_functions() {
    let mut tree = AppTree::new();
    let props = serde_json::json!({
        "min": 0.0, "max": 10.0, "step": 1.0, "value": 4.0, "disabled": false, "mine": 1
    });
    let id = tree.push_custom(tree.root(), "slider", props, "").unwrap();
    let found = slider::read(&tree, id).unwrap();
    assert_eq!(
        (&found.values[..], found.max, found.large_step),
        (&[4.0][..], 10.0, 10.0)
    );
    assert!(found.thumbs.is_empty());
    slider::increment(&mut tree, id);
    slider::set_fraction(&mut tree, id, 0.8);
    slider::decrement(&mut tree, id);
    assert_eq!(slider::read(&tree, id).unwrap().values, [7.0]);
    assert!(matches!(
        &tree.get(id).unwrap().kind,
        mikui_runtime::NodeKind::Custom { props, .. } if props["mine"] == 1
    ));
}

#[test]
fn a_field_names_and_marks_the_first_thumb() {
    let screen = Screen::new(Field::new("Volume", make(&[20.0])));
    let field = root(&screen.live.borrow());
    let thumb = {
        let tree = screen.live.borrow();
        let thumb = slider::read(&tree, slider_root(&tree)).unwrap().thumbs[0];
        let id = attr(&tree, thumb, "id").expect("an id");
        let labelled = |(_, node): &(NodeId, String)| node == "Volume";
        let (label, _) = common::texts(&tree).into_iter().find(labelled).unwrap();
        assert!(matches!(
            &tree.get(label).unwrap().kind,
            mikui_runtime::NodeKind::Text(text) if text.for_id.as_deref() == Some(&id)
        ));
        assert_eq!(attr(&tree, thumb, "aria-label").as_deref(), Some("Volume"));
        assert_eq!(attr(&tree, thumb, "aria-invalid"), None);
        thumb
    };
    let mut tree = screen.live.borrow_mut();
    set_field_errors(&mut tree, field, ["Too quiet."]).unwrap();
    assert_eq!(attr(&tree, thumb, "aria-invalid").as_deref(), Some("true"));
    set_field_errors(&mut tree, field, Vec::<String>::new()).unwrap();
    assert_eq!(attr(&tree, thumb, "aria-invalid"), None);
}

#[test]
fn a_disabled_field_disables_the_slider() {
    let screen = Screen::new(Field::new("Volume", make(&[20.0])).disabled(true));
    let tree = screen.live.borrow();
    let found = slider::read(&tree, slider_root(&tree)).unwrap();
    assert!(found.disabled);
    assert_eq!(
        attr(&tree, found.thumbs[0], "tabindex").as_deref(),
        Some("-1")
    );
}

#[test]
fn a_vertical_slider_is_as_tall_as_its_class_and_no_shorter_than_the_reference() {
    use mikui_layout::{compute_layout, Size};
    use mikui_style::measured::shadcn_nova::slider::{self as measured, Orientation};
    let least = measured::control_min_height(Orientation::Vertical).unwrap();
    let thick = measured::track_width(Orientation::Vertical).unwrap();
    for (class, height) in [("", least), ("h-60", 240.0)] {
        let screen = Screen::new(
            View::new().class("flex w-80").child(
                make(&[20.0])
                    .orientation(SliderOrientation::Vertical)
                    .class(class),
            ),
        );
        let tree = screen.live.borrow();
        let thumb = slider::read(&tree, slider_root(&tree)).unwrap().thumbs[0];
        let control = tree.get(thumb).unwrap().parent.unwrap();
        let layout = compute_layout(&tree, Size::new(1280.0, 800.0), &common::Nothing);
        let size = layout.get(control).unwrap().size;
        assert_eq!((size.width, size.height), (thick, height), "{class}");
    }
}

#[test]
fn a_field_relates_its_texts_to_the_first_thumb() {
    let screen = Screen::new(
        Field::new("Volume", make(&[20.0]))
            .description("How loud.")
            .errors(["Too quiet."]),
    );
    let tree = screen.live.borrow();
    let thumb = slider::read(&tree, slider_root(&tree)).unwrap().thumbs[0];
    let layout = mikui_layout::compute_layout(
        &tree,
        mikui_layout::Size::new(1280.0, 800.0),
        &common::Nothing,
    );
    let access = mikui_a11y::compute_accessibility_tree(&tree, &layout);
    let relations = access.field_relations(thumb).expect("relations");
    assert!(relations.labelled_by.is_some());
    assert_eq!(relations.described_by.len(), 2);
    assert!(relations.invalid);
}

#[test]
fn a_field_keeps_a_set_value_and_its_labels_target() {
    let make = || Field::new("Volume", make(&[20.0]));
    let screen = Screen::new(make());
    set(&screen, 0, 70.0);
    screen.run(make()).unwrap();
    assert_eq!(values(&screen), [70.0]);
    let tree = screen.live.borrow();
    let thumb = slider::read(&tree, slider_root(&tree)).unwrap().thumbs[0];
    let id = attr(&tree, thumb, "id").expect("an id");
    assert!(common::texts(&tree).iter().any(|&(node, _)| matches!(
        &tree.get(node).unwrap().kind,
        mikui_runtime::NodeKind::Text(text) if text.for_id.as_deref() == Some(&id)
    )));
}

#[test]
fn a_slider_with_no_values_has_one_thumb_at_the_minimum() {
    let screen = Screen::new(Slider::new().min(5.0).max(9.0).values([]));
    let tree = screen.live.borrow();
    let found = slider::read(&tree, slider_root(&tree)).unwrap();
    assert_eq!((found.values, found.thumbs.len()), (vec![5.0], 1));
}

#[test]
fn the_css_of_a_place_says_what_its_extent_does() {
    use mikui_runtime::view_geometry::{Along, AlongPart};
    // The three shapes: `Npx`, `calc((100% - Ppx) * F)` and
    // `calc(Hpx + (100% - Ppx) * F)`.
    let read = |css: &str, length: f32| {
        let numbers: Vec<f32> = css
            .split(|c: char| !c.is_ascii_digit() && c != '.')
            .filter_map(|n| n.parse().ok())
            .collect();
        match numbers[..] {
            [px] => px,
            [_, taken, factor] => (length - taken) * factor,
            [base, _, taken, factor] => base + (length - taken) * factor,
            _ => panic!("{css}"),
        }
    };
    let parts = [
        AlongPart::Point(0.37),
        AlongPart::Span {
            from: None,
            to: 0.37,
        },
        AlongPart::Span {
            from: Some(0.25),
            to: 0.75,
        },
    ];
    for part in parts {
        let along = Along {
            vertical: false,
            part,
            point: 12.0,
            across: 4.0,
        };
        let (start, size) = along.css();
        for length in [200.0, 320.0] {
            let (wanted_start, wanted_size) = along.extent(length);
            assert!(
                (read(&start, length) - wanted_start).abs() < 0.01,
                "{start}"
            );
            assert!((read(&size, length) - wanted_size).abs() < 0.01, "{size}");
        }
    }
}

#[test]
fn the_places_hold_in_a_scroll_area_and_follow_a_new_value() {
    use mikui_core::components::ScrollArea;
    use mikui_layout::{compute_layout, Size};
    let screen = Screen::new(
        View::new()
            .class("flex flex-col w-80")
            .child(ScrollArea::new().child(make(&[0.0]))),
    );
    let thumb = {
        let tree = screen.live.borrow();
        slider::read(&tree, slider_root(&tree)).unwrap().thumbs[0]
    };
    // From the control's start to the thumb's, and the two lengths.
    let place = || {
        let tree = screen.live.borrow();
        let layout = compute_layout(&tree, Size::new(1280.0, 800.0), &common::Nothing);
        let control = layout
            .get(tree.get(thumb).unwrap().parent.unwrap())
            .unwrap();
        let thumb = layout.get(thumb).unwrap();
        (
            thumb.origin.x - control.origin.x,
            control.size.width,
            thumb.size.width,
        )
    };
    let (start, length, size) = place();
    assert_eq!(start, 0.0);
    set(&screen, 0, 100.0);
    assert_eq!(place(), (length - size, length, size));
}
