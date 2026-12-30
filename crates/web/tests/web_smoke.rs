//! Smoke tests for the `mikui-web` backend contract.
//!
//! The DOM-touching paths only work in a real browser, but the contract
//! surface — the prelude re-exports + the `WebRendererRegistry` — is pure
//! Rust and can be checked natively. Backend-level construction (`Mikui::new`)
//! is browser-only; we exercise the lowering through `mikui_core::Mikui`
//! which is host-runnable.

use mikui_runtime::NodeKind;
use mikui_web::prelude::*;

#[test]
fn registry_starts_without_custom_renderers() {
    let registry = WebRendererRegistry::with_defaults();
    // Built-in node kinds bypass the registry; only Custom nodes look it up.
    assert!(!registry.has_renderer_for("anything"));
    assert!(!registry.has_fallback());
}

#[test]
fn nested_view_tree_lowers_into_runtime_with_correct_counts() {
    let core = mikui_core::components::Mikui::new()
        .child(Text::new("Title").variant(TextVariant::Heading1))
        .child(
            View::new()
                .child(Button::new("Primary").variant(ButtonVariant::Primary))
                .child(Button::new("Cancel").variant(ButtonVariant::Outline)),
        );

    let mut views = 0;
    let mut texts = 0;
    let mut buttons = 0;
    for node in core.tree().nodes() {
        match node.kind {
            NodeKind::View(_) => views += 1,
            NodeKind::Text(_) => texts += 1,
            NodeKind::Button(_) => buttons += 1,
            _ => {}
        }
    }
    assert_eq!(views, 1);
    assert_eq!(texts, 1);
    assert_eq!(buttons, 2);
}

#[test]
fn card_and_disabled_button_lower_into_runtime_correctly() {
    // #270 + #245: the Card promotion and the button-disabled fold-in,
    // exercised through the same lowering path `render_tree` consumes
    // (DOM construction itself needs a real browser — see the module doc).
    let core = mikui_core::components::Mikui::new().child(
        Card::new()
            .class("p-6")
            .child(Text::new("inside"))
            .child(Button::new("Disabled").disabled(true)),
    );

    let mut cards = 0;
    let mut disabled_buttons = 0;
    for node in core.tree().nodes() {
        match &node.kind {
            NodeKind::Card(_) => cards += 1,
            NodeKind::Button(b) if b.disabled => disabled_buttons += 1,
            _ => {}
        }
    }
    assert_eq!(cards, 1);
    assert_eq!(disabled_buttons, 1);
}

#[test]
fn toggle_lowers_into_runtime_as_a_custom_toggle_node() {
    // #580: `mikui-web`'s DOM construction (`render_node`'s "toggle"
    // special-case) needs a real browser — see the module doc — but the
    // lowering it consumes, and the write-back `mikui_core::components::
    // toggle::activate` helper every backend's activation path calls, are
    // both host-runnable.
    let core = mikui_core::components::Mikui::new()
        .child(Toggle::new().label("Airplane mode").checked(true));

    let mut toggles = 0;
    for node in core.tree().nodes() {
        if let NodeKind::Custom { type_name, props } = &node.kind {
            if type_name == "toggle" {
                toggles += 1;
                assert_eq!(props["label"], serde_json::json!("Airplane mode"));
                assert_eq!(props["checked"], serde_json::json!(true));
                assert_eq!(props["disabled"], serde_json::json!(false));
            }
        }
    }
    assert_eq!(toggles, 1);
}

#[test]
fn checkbox_lowers_into_runtime_as_a_custom_checkbox_node() {
    // #581: `mikui-web`'s DOM construction (`render_node`'s "checkbox"
    // special-case) needs a real browser — see the module doc — but the
    // lowering it consumes, and the write-back `mikui_core::components::
    // checkbox::activate` helper every backend's activation path calls,
    // are both host-runnable.
    let core = mikui_core::components::Mikui::new()
        .child(Checkbox::new().default_checked(true).indeterminate(false));

    let mut checkboxes = 0;
    for node in core.tree().nodes() {
        if let NodeKind::Custom { type_name, props } = &node.kind {
            if type_name == "checkbox" {
                checkboxes += 1;
                assert_eq!(props["checked"], serde_json::json!(true));
                assert_eq!(props["indeterminate"], serde_json::json!(false));
                assert_eq!(props["disabled"], serde_json::json!(false));
            }
        }
    }
    assert_eq!(checkboxes, 1);
}

#[test]
fn slider_lowers_into_runtime_as_elements_a_host_can_read_and_write() {
    // The DOM construction needs a real browser (`slider_dom.rs`). The
    // lowering it consumes, and the write-back `slider::set_value` that a value
    // of the input ends in, are both host-runnable.
    use mikui_core::components::slider::{self, SliderPart};
    let mut core = mikui_core::components::Mikui::new()
        .child(Slider::new().min(0.0).max(10.0).step(1.0).value(4.0));

    assert!(!core
        .tree()
        .nodes()
        .any(|node| matches!(node.kind, NodeKind::Custom { .. })));
    let parts = |part| {
        core.tree()
            .nodes()
            .filter(|node| slider::part(core.tree(), node.id) == Some(part))
            .count()
    };
    for part in [
        SliderPart::Root,
        SliderPart::Control,
        SliderPart::Track,
        SliderPart::Range,
        SliderPart::Thumb,
    ] {
        assert_eq!(parts(part), 1, "{part:?}");
    }
    let root = core.tree().get(core.tree().root()).unwrap().children[0];
    let found = slider::read(core.tree(), root).unwrap();
    assert_eq!(
        (
            found.min,
            found.max,
            found.step,
            found.values,
            found.disabled
        ),
        (0.0, 10.0, 1.0, vec![4.0], false)
    );
    slider::set_value(core.tree_mut(), found.thumbs[0], 6.6);
    assert_eq!(slider::read(core.tree(), root).unwrap().values, [7.0]);
}

#[test]
fn segmented_select_lowers_into_runtime_as_a_custom_segmented_select_node() {
    // Same reasoning as `slider_lowers_into_runtime_as_elements_a_host_can_read_and_write`
    // — the `role="radiogroup"` DOM construction needs a real browser, the
    // lowering + `mikui_core::components::segmented_select::select`
    // write-back the `onclick` handler calls do not.
    let core = mikui_core::components::Mikui::new().child(
        SegmentedSelect::new()
            .option("EN")
            .option("FR")
            .option("DE")
            .selected(1),
    );

    let mut selects = 0;
    for node in core.tree().nodes() {
        if let NodeKind::Custom { type_name, props } = &node.kind {
            if type_name == "segmented_select" {
                selects += 1;
                assert_eq!(props["options"], serde_json::json!(["EN", "FR", "DE"]));
                assert_eq!(props["selected"], serde_json::json!(1));
                assert_eq!(props["disabled"], serde_json::json!(false));
            }
        }
    }
    assert_eq!(selects, 1);
}

#[test]
fn radio_group_lowers_into_runtime_as_a_custom_radio_group_node() {
    // #581: `mikui-web`'s DOM construction (`render_node`'s
    // "radio_group" special-case) needs a real browser — see the module
    // doc — but the lowering + `mikui_core::components::radio_group::
    // select` write-back the `onchange` handler calls do not.
    let core = mikui_core::components::Mikui::new().child(
        RadioGroup::new()
            .option("Small")
            .option("Medium")
            .option("Large")
            .selected(1),
    );

    let mut groups = 0;
    for node in core.tree().nodes() {
        if let NodeKind::Custom { type_name, props } = &node.kind {
            if type_name == "radio_group" {
                groups += 1;
                assert_eq!(
                    props["options"],
                    serde_json::json!(["Small", "Medium", "Large"])
                );
                assert_eq!(props["selected"], serde_json::json!(1));
                assert_eq!(props["disabled"], serde_json::json!(false));
            }
        }
    }
    assert_eq!(groups, 1);
}

#[test]
fn textarea_lowers_into_runtime_as_a_custom_textarea_node() {
    // #581: `mikui-web`'s DOM construction (`render_node`'s "textarea"
    // special-case) needs a real browser — see the module doc — but the
    // lowering + `mikui_core::components::textarea::edit` write-back the
    // `oninput`/`onblur`/`selectionchange` handlers call do not.
    let core = mikui_core::components::Mikui::new().child(Textarea::new("hello\nworld").rows(5));

    let mut textareas = 0;
    for node in core.tree().nodes() {
        if let NodeKind::Custom { type_name, props } = &node.kind {
            if type_name == "textarea" {
                textareas += 1;
                assert_eq!(props["value"], serde_json::json!("hello\nworld"));
                assert_eq!(props["rows"], serde_json::json!(5));
                assert_eq!(props["disabled"], serde_json::json!(false));
                assert_eq!(props["caret"], serde_json::json!("hello\nworld".len()));
                assert_eq!(props["anchor"], serde_json::json!(null));
            }
        }
    }
    assert_eq!(textareas, 1);
}

#[test]
fn textarea_edit_write_back_is_host_runnable_without_a_browser() {
    // The `sync_textarea`/`render_textarea` DOM glue needs a real
    // browser, but the write-back path it drives —
    // `mikui_core::components::textarea::edit` — does not, same as
    // `radio_group_lowers_into_runtime_as_a_custom_radio_group_node`
    // above exercises for `select`.
    let mut core = mikui_core::components::Mikui::new().child(Textarea::new("ab"));
    let root = core.tree().get(core.tree().root()).unwrap();
    let id = root.children[0];

    mikui_core::components::textarea::edit(core.tree_mut(), id, |state| {
        state.move_left(false);
        state.insert_newline();
    });

    let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
        panic!("expected a Custom node")
    };
    assert_eq!(props["value"], serde_json::json!("a\nb"));
}

#[test]
fn tabs_lowers_into_runtime_as_a_wrapper_with_a_tabs_bar_and_one_panel_per_tab() {
    // #581: `mikui-web`'s DOM construction (`render_node`'s "tabs"
    // special-case) needs a real browser — see the module doc — but the
    // lowering (`Tabs::lower_to_tree`'s "wrapper View + a Custom bar +
    // sibling panel Views" shape — see that type's own doc for
    // why no backend's `Custom` node owns real children) + the
    // `mikui_core::components::tabs::select` write-back `render_tabs`'s
    // `onclick`/`onkeydown` handlers call do not.
    let core = mikui_core::components::Mikui::new().child(
        Tabs::new()
            .tab("Account", Text::new("Account panel"))
            .tab("Password", Text::new("Password panel"))
            .default_selected(1),
    );

    let root = core.tree().get(core.tree().root()).unwrap();
    let wrapper_id = root.children[0];
    let wrapper = core.tree().get(wrapper_id).unwrap();
    assert_eq!(wrapper.children.len(), 3, "one bar + one panel per tab");

    let bar = core.tree().get(wrapper.children[0]).unwrap();
    let NodeKind::Custom { type_name, props } = &bar.kind else {
        panic!("expected the first child to be the \"tabs\" Custom bar")
    };
    assert_eq!(type_name, "tabs");
    assert_eq!(props["labels"], serde_json::json!(["Account", "Password"]));
    assert_eq!(props["selected"], serde_json::json!(1));
    assert_eq!(props["disabled"], serde_json::json!(false));

    let panel0 = core.tree().get(wrapper.children[1]).unwrap();
    let panel1 = core.tree().get(wrapper.children[2]).unwrap();
    assert_eq!(panel0.class.raw(), "hidden");
    assert_eq!(panel1.class.raw(), "");
}

#[test]
fn tabs_select_write_back_is_host_runnable_without_a_browser() {
    // The `sync_tabs`/`render_tabs` DOM glue needs a real browser, but
    // the write-back path it drives — `mikui_core::components::tabs::
    // select`/`select_next` — does not, same as
    // `textarea_edit_write_back_is_host_runnable_without_a_browser`
    // above exercises for `edit`.
    let mut core = mikui_core::components::Mikui::new().child(
        Tabs::new()
            .tab("A", Text::new("a"))
            .tab("B", Text::new("b")),
    );
    let root = core.tree().get(core.tree().root()).unwrap();
    let wrapper_id = root.children[0];
    let bar_id = core.tree().get(wrapper_id).unwrap().children[0];

    mikui_core::components::tabs::select_next(core.tree_mut(), bar_id);

    let NodeKind::Custom { props, .. } = &core.tree().get(bar_id).unwrap().kind else {
        panic!("expected a Custom node")
    };
    assert_eq!(props["selected"], serde_json::json!(1));
    let wrapper = core.tree().get(wrapper_id).unwrap();
    assert_eq!(
        core.tree().get(wrapper.children[1]).unwrap().class.raw(),
        "hidden"
    );
    assert_eq!(
        core.tree().get(wrapper.children[2]).unwrap().class.raw(),
        ""
    );
}

#[test]
fn select_lowers_into_runtime_as_a_custom_select_node() {
    // #581: `mikui-web`'s DOM construction (`render_node`'s "select"
    // special-case — a real `<select>`/`<option>` pair) needs a real
    // browser — see the module doc — but the lowering + `mikui_core::
    // components::select::select` write-back the `onchange` handler
    // calls do not.
    let core = mikui_core::components::Mikui::new().child(
        SelectComponent::new()
            .option("Light")
            .option("Dark")
            .option("System")
            .selected(1),
    );

    let mut selects = 0;
    for node in core.tree().nodes() {
        if let NodeKind::Custom { type_name, props } = &node.kind {
            if type_name == "select" {
                selects += 1;
                assert_eq!(
                    props["options"],
                    serde_json::json!(["Light", "Dark", "System"])
                );
                assert_eq!(props["selected"], serde_json::json!(1));
                assert_eq!(props["disabled"], serde_json::json!(false));
            }
        }
    }
    assert_eq!(selects, 1);
}

#[test]
fn select_write_back_is_host_runnable_without_a_browser() {
    // The `sync_select`/`render_select` DOM glue needs a real browser,
    // but the write-back path it drives — `mikui_core::components::
    // select::select` — does not, same as
    // `radio_group_lowers_into_runtime_as_a_custom_radio_group_node`
    // above exercises for `radio_group::select`.
    let mut core =
        mikui_core::components::Mikui::new().child(SelectComponent::new().option("A").option("B"));
    // A real Select's trigger is inside its wrapper.
    let root = core.tree().get(core.tree().root()).unwrap();
    let id = core.tree().get(root.children[0]).unwrap().children[0];

    mikui_core::components::select::select(core.tree_mut(), id, 1);

    let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
        panic!("expected a Custom node")
    };
    assert_eq!(props["selected"], serde_json::json!(1));
    assert_eq!(props["open"], serde_json::json!(false));
}

#[test]
fn badge_lowers_into_runtime_as_a_custom_badge_node() {
    // #580: `mikui-web`'s DOM construction (`render_node`'s "badge"
    // special-case) needs a real browser — see the module doc — but the
    // lowering it consumes is host-runnable, same as every other case
    // above.
    let core = mikui_core::components::Mikui::new().child(
        Badge::new("v1.0")
            .variant(BadgeVariant::Destructive)
            .size(BadgeSize::Sm),
    );

    let mut badges = 0;
    for node in core.tree().nodes() {
        if let NodeKind::Custom { type_name, props } = &node.kind {
            if type_name == "badge" {
                badges += 1;
                assert_eq!(props["label"], serde_json::json!("v1.0"));
                assert_eq!(props["variant"], serde_json::json!("destructive"));
                assert_eq!(props["size"], serde_json::json!("sm"));
            }
        }
    }
    assert_eq!(badges, 1);
}

#[test]
fn separator_lowers_into_runtime_as_a_custom_separator_node() {
    // #581: `mikui-web`'s DOM construction (`render_node`'s "separator"
    // special-case) needs a real browser — see the module doc — but the
    // lowering it consumes is host-runnable, same as every other case
    // above.
    let core = mikui_core::components::Mikui::new().child(
        Separator::new()
            .orientation(SeparatorOrientation::Vertical)
            .decorative(false),
    );

    let mut separators = 0;
    for node in core.tree().nodes() {
        if let NodeKind::Custom { type_name, props } = &node.kind {
            if type_name == "separator" {
                separators += 1;
                assert_eq!(props["orientation"], serde_json::json!("vertical"));
                assert_eq!(props["decorative"], serde_json::json!(false));
            }
        }
    }
    assert_eq!(separators, 1);
}

#[test]
fn a_node_s_transform_set_through_apptree_is_visible_on_the_lowered_node() {
    // #267: `mikui-web`'s DOM rendering reads `Node::transform` directly
    // (see `render::transform_css`'s own unit tests for the CSS it
    // produces) — this proves the value a host sets via
    // `AppTree::set_rotation`/`set_scale`/`set_opacity` actually lands on
    // the same node `render_node` would read, through the same lowering
    // path `render_tree` consumes (DOM construction itself needs a real
    // browser — see the module doc).
    let mut core = mikui_core::components::Mikui::new().child(Text::new("needle"));
    let text_id = core.tree().get(core.tree().root()).unwrap().children[0];

    assert!(core.tree().get(text_id).unwrap().transform.is_identity());

    core.tree_mut().set_rotation(text_id, 1.25);
    core.tree_mut().set_scale(text_id, 0.5);
    core.tree_mut().set_opacity(text_id, 0.75);

    let transform = core.tree().get(text_id).unwrap().transform;
    assert_eq!(transform.rotation, 1.25);
    assert_eq!(transform.scale, 0.5);
    assert_eq!(transform.opacity, 0.75);
    assert!(!transform.is_identity());
}

#[test]
fn text_field_lowers_into_runtime_with_its_props() {
    // #312: exercised through the same lowering path `render_tree`
    // consumes — DOM construction itself needs a real browser (see the
    // module doc).
    let core = mikui_core::components::Mikui::new().child(
        TextField::new("hi")
            .placeholder("Email")
            .disabled(false)
            .invalid(true)
            .id("email-field"),
    );

    let mut fields = 0;
    for node in core.tree().nodes() {
        if let NodeKind::TextField(f) = &node.kind {
            fields += 1;
            assert_eq!(f.value, "hi");
            assert_eq!(f.placeholder, "Email");
            assert!(!f.disabled);
            assert!(f.invalid);
            // #405/#564: the HTML `id` attribute `mikui-web` sets on the
            // rendered `<input>` (see `text_field_renders_id_attribute`
            // in `tests/text_field_attrs.rs` for the actual DOM assertion).
            assert_eq!(f.id.as_deref(), Some("email-field"));
        }
    }
    assert_eq!(fields, 1);
}
