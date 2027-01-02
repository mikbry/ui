//! Backend-agnostic smoke tests for the `mikui-core` component contract.
//!
//! These tests exist so the shared component model — used by every backend
//! crate (`mikui-web`, `mikui-console`, `mikui-graphics`, …) — catches basic
//! regressions in construction and traversal before they leak into a
//! downstream backend or example.
//!
//! Sprint 4 reshape: the contract is now "build a `Mikui`, walk the
//! `AppTree`". Backends consume the runtime tree (per ADR 0005), not a
//! `Vec<Box<dyn Component>>`. These tests assert the new shape; the
//! v0.4.x downcast-style traversal moved into `mikui-runtime`'s tree walker.

use std::cell::Cell;
use std::rc::Rc;

use mikui_core::prelude::*;
use mikui_runtime::NodeKind;

/// Walk an `AppTree` and count View / Text / Button nodes the way a
/// renderer would. Mirrors the walk pattern in `mikui-console` and
/// `mikui-web` post-runtime-rewire.
#[derive(Default)]
struct NodeCounts {
    views: usize,
    texts: usize,
    buttons: usize,
    cards: usize,
    text_fields: usize,
    scroll_areas: usize,
    tables: usize,
}

fn count_nodes(app: &Mikui) -> NodeCounts {
    let mut counts = NodeCounts::default();
    for node in app.tree().nodes() {
        match &node.kind {
            NodeKind::View(_) => counts.views += 1,
            NodeKind::Text(_) => counts.texts += 1,
            NodeKind::Button(_) => counts.buttons += 1,
            NodeKind::Card(_) => counts.cards += 1,
            NodeKind::TextField(_) => counts.text_fields += 1,
            NodeKind::ScrollArea(_) => counts.scroll_areas += 1,
            NodeKind::Table(_) => counts.tables += 1,
            NodeKind::Root
            | NodeKind::Image(_)
            | NodeKind::Icon(_)
            | NodeKind::Custom { .. }
            | NodeKind::TableSection(_)
            | NodeKind::TableRow(_)
            | NodeKind::TableCell(_)
            | NodeKind::TableCaption(_) => {}
        }
    }
    counts
}

#[test]
fn deeply_nested_tree_is_traversable() {
    let app = Mikui::new()
        .child(
            View::new().child(
                View::new()
                    .child(Text::new("title"))
                    .child(View::new().child(Button::new("ok"))),
            ),
        )
        .child(Text::new("footer"));

    let counts = count_nodes(&app);
    assert_eq!(counts.views, 3, "expected 3 nested views");
    assert_eq!(counts.texts, 2, "expected title + footer");
    assert_eq!(counts.buttons, 1, "expected the single primary button");
}

#[test]
fn card_counts_as_its_own_node_kind_during_traversal() {
    // #270: `Card` is a distinct `NodeKind`, not a `View` carrying a
    // `bg-card` class — a traversal that counts by kind must see it as
    // such.
    let app = Mikui::new().child(
        View::new().child(
            Card::new()
                .child(Text::new("inside"))
                .child(Button::new("ok")),
        ),
    );

    let counts = count_nodes(&app);
    assert_eq!(counts.views, 1);
    assert_eq!(counts.cards, 1);
    assert_eq!(counts.texts, 1);
    assert_eq!(counts.buttons, 1);
}

#[test]
fn scroll_area_counts_as_its_own_node_kind_during_traversal() {
    // #328: `ScrollArea` is a distinct `NodeKind`, following the same
    // promotion pattern `Card`/`TextField`/`Image` proved (ADR 0015).
    let app = Mikui::new().child(
        View::new().child(
            ScrollArea::new()
                .child(Text::new("inside"))
                .child(Button::new("ok")),
        ),
    );

    let counts = count_nodes(&app);
    assert_eq!(counts.views, 1);
    assert_eq!(counts.scroll_areas, 1);
    assert_eq!(counts.texts, 1);
    assert_eq!(counts.buttons, 1);
}

#[test]
fn table_counts_as_its_own_node_kind_during_traversal() {
    // #274: `Table` is a distinct `NodeKind`, following the same promotion
    // pattern `Card`/`ScrollArea`/`TextField` proved (ADR 0015).
    let app = Mikui::new().child(
        View::new().child(
            Table::new()
                .header(TableRow::new().cell(TableCell::header_text("Name")))
                .row(TableRow::new().cell(TableCell::text("Ada"))),
        ),
    );

    let counts = count_nodes(&app);
    assert_eq!(counts.views, 1);
    assert_eq!(counts.tables, 1);
    assert_eq!(counts.texts, 2, "header label + body cell text");
}

#[test]
fn text_field_counts_as_its_own_node_kind_and_carries_its_props() {
    // #312: `TextField` is a distinct `NodeKind`, following the same
    // promotion pattern `Card` proved (#270/#301).
    let app = Mikui::new().child(
        View::new().child(
            TextField::new("hi")
                .placeholder("Email")
                .disabled(false)
                .invalid(true),
        ),
    );

    let counts = count_nodes(&app);
    assert_eq!(counts.views, 1);
    assert_eq!(counts.text_fields, 1);

    let root = app.tree().get(app.tree().root()).unwrap();
    let view = app.tree().get(root.children[0]).unwrap();
    let NodeKind::TextField(f) = &app.tree().get(view.children[0]).unwrap().kind else {
        panic!("expected TextField")
    };
    assert_eq!(f.value, "hi");
    assert_eq!(f.caret, 2);
    assert_eq!(f.placeholder, "Email");
    assert!(!f.disabled);
    assert!(f.invalid);
}

#[test]
fn view_preserves_class_through_construction() {
    let app = Mikui::new().child(
        View::new()
            .class("p-6 gap-4 flex-col")
            .child(Text::new("a"))
            .child(Text::new("b")),
    );

    let root = app.tree().get(app.tree().root()).unwrap();
    let view = app.tree().get(root.children[0]).unwrap();
    assert_eq!(view.class.raw(), "p-6 gap-4 flex-col");
    assert_eq!(view.children.len(), 2);
}

#[test]
fn text_records_content_class_and_variant() {
    let app = Mikui::new().child(
        Text::new("hello")
            .class("text-2xl font-bold")
            .variant(TextVariant::Heading1),
    );

    let root = app.tree().get(app.tree().root()).unwrap();
    let text_id = root.children[0];
    let text = app.tree().get(text_id).unwrap();
    let NodeKind::Text(t) = &text.kind else {
        panic!("expected Text")
    };
    assert_eq!(t.content, "hello");
    assert_eq!(text.class.raw(), "text-2xl font-bold");
    assert_eq!(t.variant, TextVariant::Heading1);
}

#[test]
fn button_round_trips_every_variant() {
    let variants = [
        ButtonVariant::Primary,
        ButtonVariant::Secondary,
        ButtonVariant::Destructive,
        ButtonVariant::Outline,
        ButtonVariant::Ghost,
        ButtonVariant::Link,
    ];

    for variant in variants {
        let app = Mikui::new().child(Button::new("ok").variant(variant));
        let root = app.tree().get(app.tree().root()).unwrap();
        let NodeKind::Button(b) = &app.tree().get(root.children[0]).unwrap().kind else {
            panic!("expected Button")
        };
        assert_eq!(b.label, "ok");
        assert_eq!(b.variant, variant);
        assert!(b.on_press.is_none(), "no handler attached");
    }
}

#[test]
fn button_handler_fires_through_action_registry() {
    let pressed = Rc::new(Cell::new(0u32));
    let pressed_in = Rc::clone(&pressed);

    let app = Mikui::new().child(Button::new("click").on_press(move || {
        pressed_in.set(pressed_in.get() + 1);
    }));

    let root = app.tree().get(app.tree().root()).unwrap();
    let NodeKind::Button(b) = &app.tree().get(root.children[0]).unwrap().kind else {
        panic!("expected Button")
    };
    let action = b.on_press.expect("handler should be registered");
    app.tree().actions().fire(action);
    app.tree().actions().fire(action);
    assert_eq!(pressed.get(), 2, "handler must fire twice");
}

#[test]
fn mikui_root_accepts_multiple_children() {
    let app = Mikui::new()
        .child(Text::new("a"))
        .child(Text::new("b"))
        .child(View::new().child(Button::new("go")));

    assert_eq!(app.children_len(), 3);
}

#[test]
fn headless_button_state_machine_matches_contract() {
    let pressed = Rc::new(Cell::new(false));
    let pressed_in = Rc::clone(&pressed);

    let mut headless = HeadlessButton::builder()
        .text("ok")
        .on_click(move || pressed_in.set(true))
        .build();

    assert!(!headless.is_pressed());
    assert!(!headless.is_focused());

    headless.press();
    assert!(headless.is_pressed());
    headless.release();
    assert!(!headless.is_pressed());
    assert!(pressed.get(), "release must propagate to on_click");

    headless.set_disabled(true);
    pressed.set(false);
    headless.click();
    assert!(
        !pressed.get(),
        "disabled headless button must swallow clicks"
    );
}

#[test]
fn headless_toggle_only_fires_on_change() {
    let changes = Rc::new(Cell::new(0u32));
    let changes_in = Rc::clone(&changes);

    // #580: the prelude's plain `Toggle` now names the declarative
    // `mikui_core::components::Toggle` (matching `Button`/`MenuList`'s own
    // "component gets the plain name" convention) — the headless type this
    // test actually exercises is `HeadlessToggle`.
    let mut toggle = HeadlessToggle::builder()
        .on_change(move |_| changes_in.set(changes_in.get() + 1))
        .build();

    assert!(!toggle.is_checked());
    toggle.set_checked(true);
    toggle.set_checked(true); // duplicate must not refire
    toggle.toggle();
    assert!(!toggle.is_checked());
    assert_eq!(changes.get(), 2);
}

#[test]
fn headless_menu_list_keyboard_navigation_wraps_and_confirms() {
    let selected = Rc::new(Cell::new(None));
    let selected_in = Rc::clone(&selected);

    let mut menu = HeadlessMenuList::builder()
        .item("New Game")
        .item("Continue")
        .item("Quit")
        .on_select(move |index| selected_in.set(Some(index)))
        .build();

    // A freshly-built menu already has a visually distinct selection
    // (acceptance criterion #2) without requiring a first keypress.
    assert_eq!(menu.selected_index(), Some(0));

    menu.handle_key_down("ArrowUp");
    assert_eq!(
        menu.selected_index(),
        Some(2),
        "up from the first item must wrap to the last"
    );

    menu.handle_key_down("ArrowDown");
    menu.handle_key_down("ArrowDown");
    assert_eq!(menu.selected_index(), Some(1));

    menu.handle_key_down("Enter");
    assert_eq!(selected.get(), Some(1), "Enter must confirm the selection");

    // Tab/Escape stay out of the menu's hands — a surrounding modal's
    // focus trap (#188) owns those without the menu fighting it.
    menu.handle_key_down("Tab");
    menu.handle_key_down("Escape");
    assert_eq!(menu.selected_index(), Some(1));
}

#[test]
fn prelude_exposes_both_command_and_navigation_menus() {
    let mut bar = HeadlessMenubar::new(vec![MenubarMenu::new("File").item("Open")]);
    let mut navigation = HeadlessNavigationMenu::new(vec![NavigationItem::Group {
        label: "Learn".into(),
        links: vec![NavigationLink::new("Overview", "#overview")],
    }]);

    assert_eq!(bar.key_down(&Key::Down), MenubarKeyResult::Handled);
    let command = MenubarSelection { menu: 0, item: 0 };
    assert_eq!(bar.focus_target(), Some(MenubarFocus::Item(command)));

    let outcome = navigation.key(NavigationTarget::Item(0), NavigationKey::Down, false);
    let link = NavigationTarget::Link { group: 0, index: 0 };
    assert_eq!(outcome.focus, Some(link));
    assert_eq!(
        bar.key_down(&Key::Enter),
        MenubarKeyResult::Selected(command)
    );
    assert_eq!(navigation.press(link).activate, Some(link));
}
