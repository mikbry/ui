use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{Direction, NodeKind};

use super::*;
use crate::components::view_input::{ViewEvent, ViewInput, ViewResponse};
use crate::components::{Button, Mikui, Text, View};

fn wrapper(app: &Mikui) -> NodeId {
    app.tree().get(app.tree().root()).unwrap().children[0]
}

fn reading(app: &Mikui) -> TabsReading {
    read(app.tree(), wrapper(app)).unwrap()
}

/// A panel's class but for its text size: whether it is hidden.
fn panel_class(app: &Mikui, panel: NodeId) -> String {
    let class = app.tree().get(panel).unwrap().class.raw();
    class.strip_prefix("text-sm").unwrap().trim().to_owned()
}

fn panels(app: &Mikui) -> Vec<NodeId> {
    reading(app).panels.into_iter().flatten().collect()
}

fn attribute(app: &Mikui, id: NodeId, name: &str) -> Option<String> {
    let attributes = app.tree().presentation::<ElementAttributes>(id)?;
    let found = attributes.0.iter().find(|(key, _)| *key == name);
    found.map(|(_, value)| value.clone())
}

type Log = Rc<RefCell<Vec<usize>>>;

fn three(log: &Log) -> Tabs {
    let log = Rc::clone(log);
    Tabs::new()
        .tab("A", View::new())
        .tab("B", View::new())
        .tab("C", View::new())
        .on_change(move |index| log.borrow_mut().push(index))
}

/// Give the tabs an event as a host does, and call what they report.
fn send(app: &mut Mikui, root: NodeId, event: ViewEvent<'_>) -> bool {
    let taken = ViewInput::dispatch(app.tree_mut(), root, event, 840.);
    let response = app.tree().binding::<ViewResponse>(root).cloned();
    if let Some(notify) = response.and_then(|response| response.take_notification()) {
        notify();
    }
    taken
}

fn key(app: &mut Mikui, at: usize, name: &str) -> bool {
    let trigger = reading(app).triggers[at];
    let root = wrapper(app);
    send(app, root, ViewEvent::Key(trigger, name))
}

fn click(app: &mut Mikui, at: usize) -> bool {
    let trigger = reading(app).triggers[at];
    let root = wrapper(app);
    send(app, root, ViewEvent::Activate(trigger))
}

fn state(app: &Mikui) -> (Option<usize>, Option<usize>) {
    let reading = reading(app);
    (reading.selected, reading.tab_stop)
}

fn focus(app: &Mikui) -> Option<NodeId> {
    let reading = reading(app);
    ViewInput::focus_target(app.tree(), reading.triggers[0])
}

#[test]
fn tabs_lowers_to_a_wrapper_view_with_a_list_and_one_panel_per_tab() {
    let app = Mikui::new().child(
        Tabs::new()
            .tab("Account", Text::new("account content"))
            .tab("Password", Text::new("password content"))
            .default_selected(1),
    );
    let reading = reading(&app);
    let children = &app.tree().get(wrapper(&app)).unwrap().children;
    assert_eq!(children[0], reading.list);
    assert_eq!(app.tree().get(reading.list).unwrap().children.len(), 2);
    assert_eq!(reading.selected, Some(1));
    assert_eq!(reading.labels, ["Account", "Password"]);
    assert_eq!(panels(&app), children[1..], "one panel per tab");
    assert_eq!(panel_class(&app, children[1]), "hidden");
    assert_eq!(panel_class(&app, children[2]), "");
    assert!(!app.tree().nodes().any(|node| matches!(
        &node.kind,
        NodeKind::Custom { type_name, .. } if type_name == "tabs"
    )));
}

#[test]
fn select_moves_the_selection_and_toggles_the_matching_panels_hidden_class() {
    let mut app = Mikui::new().child(
        Tabs::new()
            .tab("A", View::new())
            .tab("B", View::new())
            .tab("C", View::new()),
    );
    let list = reading(&app).list;
    let fired = select(app.tree_mut(), list, 2);
    assert!(fired.is_none(), "no on_change was registered");
    assert_eq!(state(&app), (Some(2), Some(2)));
    let panels = panels(&app);
    assert_eq!(panel_class(&app, panels[0]), "hidden");
    assert_eq!(panel_class(&app, panels[1]), "hidden");
    assert_eq!(panel_class(&app, panels[2]), "");
}

#[test]
fn select_next_and_previous_wrap_at_the_ends() {
    let mut app = Mikui::new().child(three(&Log::default()));
    let root = wrapper(&app);
    select_previous(app.tree_mut(), root);
    assert_eq!(
        reading(&app).selected,
        Some(2),
        "previous from the first tab must wrap to the last"
    );
    select_next(app.tree_mut(), root);
    assert_eq!(reading(&app).selected, Some(0));
}

#[test]
fn activate_fires_on_change_with_the_new_index() {
    let log = Log::default();
    let mut app = Mikui::new().child(three(&log));
    let root = wrapper(&app);
    let action = select_next(app.tree_mut(), root).expect("on_change registers an action");
    app.tree().actions().fire(action);
    assert_eq!(*log.borrow(), [1]);
}

#[test]
fn activate_on_a_disabled_tabs_is_a_no_op() {
    let mut app = Mikui::new().child(
        Tabs::new()
            .tab("A", View::new())
            .tab("B", View::new())
            .disabled(true),
    );
    let root = wrapper(&app);
    assert!(select_next(app.tree_mut(), root).is_none());
    assert_eq!(reading(&app).selected, Some(0));
    assert_eq!(
        panel_class(&app, panels(&app)[1]),
        "hidden",
        "a no-op activation must not touch panel visibility either"
    );
}

#[test]
fn activate_on_a_non_tabs_node_is_a_no_op() {
    let mut app = Mikui::new().child(crate::components::Badge::new("x"));
    let id = wrapper(&app);
    assert!(select_next(app.tree_mut(), id).is_none());
    assert!(read(app.tree(), id).is_none());
}

#[test]
fn out_of_range_initial_selection_clamps_at_lowering_time() {
    let app = Mikui::new().child(
        Tabs::new()
            .tab("A", View::new())
            .tab("B", View::new())
            .default_selected(99),
    );
    assert_eq!(reading(&app).selected, Some(1));
    assert_eq!(panel_class(&app, panels(&app)[1]), "");
}

#[test]
fn select_first_and_last_jump_and_toggle_panels() {
    let mut app = Mikui::new().child(three(&Log::default()).default_selected(1));
    let root = wrapper(&app);
    let panels = panels(&app);
    select_last(app.tree_mut(), root);
    assert_eq!(reading(&app).selected, Some(2));
    assert_eq!(panel_class(&app, panels[2]), "");
    select_first(app.tree_mut(), root);
    assert_eq!(reading(&app).selected, Some(0));
    assert_eq!(panel_class(&app, panels[0]), "");
    assert_eq!(panel_class(&app, panels[2]), "hidden");
}

#[test]
fn a_tab_without_content_has_no_panel() {
    let mut app = Mikui::new().child(
        Tabs::new()
            .tab("A", Text::new("a"))
            .item(TabItem::new("B"))
            .tab("C", Text::new("c")),
    );
    let found = reading(&app).panels;
    assert_eq!(
        found.iter().map(Option::is_some).collect::<Vec<_>>(),
        [true, false, true]
    );
    assert_eq!(app.tree().get(wrapper(&app)).unwrap().children.len(), 3);
    let root = wrapper(&app);
    select(app.tree_mut(), root, 1);
    for panel in panels(&app) {
        assert_eq!(panel_class(&app, panel), "hidden");
    }
    let trigger = reading(&app).triggers[1];
    assert_eq!(
        attribute(&app, trigger, "aria-selected").unwrap(),
        "true",
        "a tab without a panel is still selected"
    );
    assert_eq!(attribute(&app, trigger, "aria-controls"), None);
    select(app.tree_mut(), root, 2);
    assert_eq!(panel_class(&app, found[2].unwrap()), "");
}

#[test]
fn the_start_tab_is_the_first_enabled_one() {
    let app = Mikui::new().child(
        Tabs::new()
            .item(TabItem::new("A").disabled(true))
            .item(TabItem::new("B")),
    );
    assert_eq!(state(&app), (Some(1), Some(1)));
}

#[test]
fn the_elements_carry_the_references_attributes() {
    let app = Mikui::new().child(
        Tabs::new()
            .tab("A", View::new())
            .item(TabItem::new("B").disabled(true))
            .variant(Variant::Line)
            .orientation(Orientation::Vertical),
    );
    let reading = reading(&app);
    let at = |id, name| attribute(&app, id, name);
    let root = wrapper(&app);
    assert_eq!(at(root, "data-slot").unwrap(), "tabs");
    assert_eq!(at(root, "data-orientation").unwrap(), "vertical");
    assert_eq!(at(reading.list, "role").unwrap(), "tablist");
    assert_eq!(at(reading.list, "data-slot").unwrap(), "tabs-list");
    assert_eq!(at(reading.list, "data-variant").unwrap(), "line");
    assert_eq!(at(reading.list, "data-orientation").unwrap(), "vertical");
    assert_eq!(at(reading.list, "aria-orientation"), None);
    let [first, second] = [reading.triggers[0], reading.triggers[1]];
    let panel = reading.panels[0].unwrap();
    assert_eq!(at(first, "role").unwrap(), "tab");
    assert_eq!(at(first, "data-slot").unwrap(), "tabs-trigger");
    assert_eq!(at(first, "data-orientation").unwrap(), "vertical");
    assert_eq!(at(first, "aria-selected").unwrap(), "true");
    assert_eq!(at(first, "data-active").unwrap(), "");
    assert_eq!(at(first, "tabindex").unwrap(), "0");
    assert_eq!(at(first, "aria-controls"), at(panel, "id"));
    assert_eq!(at(first, "aria-label"), None);
    assert_eq!(at(first, "aria-disabled").unwrap(), "false");
    assert_eq!(at(second, "aria-selected").unwrap(), "false");
    assert_eq!(at(second, "data-active"), None);
    assert_eq!(at(second, "tabindex").unwrap(), "-1");
    assert_eq!(at(second, "aria-disabled").unwrap(), "true");
    assert_eq!(at(second, "data-disabled").unwrap(), "");
    assert_eq!(at(second, "aria-controls"), None);
    assert_eq!(at(panel, "role").unwrap(), "tabpanel");
    assert_eq!(at(panel, "data-slot").unwrap(), "tabs-content");
    assert_eq!(at(panel, "tabindex").unwrap(), "0");
    assert_eq!(at(panel, "aria-labelledby"), at(first, "id"));
}

#[test]
fn icons_stand_at_their_end_and_say_so() {
    let icon = crate::components::icon::fixture::check_document;
    let app = Mikui::new().child(
        Tabs::new()
            .item(TabItem::new("A").icon(icon()))
            .item(TabItem::new("B").icon_at(ButtonIconPosition::Start, icon()))
            .item(TabItem::new("C").icon_at(ButtonIconPosition::End, icon())),
    );
    let found: Vec<_> = reading(&app)
        .triggers
        .iter()
        .map(|&trigger| {
            let children = &app.tree().get(trigger).unwrap().children;
            let at = children
                .iter()
                .position(|&id| matches!(app.tree().get(id).unwrap().kind, NodeKind::Icon(_)))
                .unwrap();
            (at, attribute(&app, children[at], "data-icon"))
        })
        .collect();
    assert_eq!(
        found,
        [
            (0, None),
            (0, Some("inline-start".into())),
            (1, Some("inline-end".into())),
        ]
    );
}

#[test]
fn keys_move_the_stop_and_enter_or_space_select() {
    let log = Log::default();
    let mut app = Mikui::new().child(three(&log));
    assert!(key(&mut app, 0, "ArrowRight"));
    assert_eq!(state(&app), (Some(0), Some(1)));
    assert_eq!(focus(&app), Some(reading(&app).triggers[1]));
    assert!(log.borrow().is_empty());
    assert!(key(&mut app, 1, "Enter"));
    assert!(key(&mut app, 1, "End"));
    assert!(key(&mut app, 2, " "));
    assert!(key(&mut app, 2, "Home"));
    assert_eq!(state(&app), (Some(2), Some(0)));
    assert!(key(&mut app, 0, "ArrowLeft"));
    assert_eq!(state(&app), (Some(2), Some(2)));
    assert_eq!(*log.borrow(), [1, 2]);
    for name in ["Control+Enter", "ArrowUp", "ArrowDown", "a"] {
        assert!(!key(&mut app, 2, name), "{name}");
    }
}

#[test]
fn right_to_left_reverses_the_arrows() {
    let mut app = Mikui::new().child(three(&Log::default()));
    let root = wrapper(&app);
    assert!(app.tree_mut().set_direction(root, Some(Direction::Rtl)));
    key(&mut app, 0, "ArrowRight");
    assert_eq!(state(&app).1, Some(2));
    key(&mut app, 2, "ArrowLeft");
    assert_eq!(state(&app).1, Some(0));
}

#[test]
fn shifted_names_are_taken_and_change_nothing() {
    let mut app = Mikui::new().child(three(&Log::default()).activate_on_focus(true));
    for name in [
        "ArrowLeft",
        "ArrowRight",
        "ArrowUp",
        "ArrowDown",
        "Home",
        "End",
    ] {
        let name = crate::components::view_input::shifted_key(name).unwrap();
        assert!(key(&mut app, 1, name), "{name}");
        assert_eq!(state(&app), (Some(0), Some(0)), "{name}");
    }
}

#[test]
fn a_key_is_counted_from_the_trigger_that_received_it() {
    let mut app = Mikui::new().child(three(&Log::default()));
    assert!(key(&mut app, 1, "ArrowRight"));
    assert_eq!(state(&app), (Some(0), Some(2)));
    assert!(key(&mut app, 1, "Enter"));
    assert_eq!(state(&app), (Some(1), Some(1)));
}

#[test]
fn a_held_enter_or_space_is_dropped_and_held_arrows_go_on() {
    let app = Mikui::new().child(three(&Log::default()));
    let trigger = reading(&app).triggers[1];
    for (name, dropped) in [
        ("Enter", true),
        (" ", true),
        ("ArrowRight", false),
        ("Home", false),
    ] {
        assert_eq!(
            ViewInput::consume_repeat(app.tree(), trigger, name),
            dropped,
            "{name}"
        );
    }
}

#[test]
fn a_secondary_press_moves_the_stop_and_selects_nothing() {
    let log = Log::default();
    let mut app = Mikui::new().child(three(&log).activate_on_focus(true));
    let root = wrapper(&app);
    let third = reading(&app).triggers[2];

    assert!(send(&mut app, root, ViewEvent::SecondaryPress(third)));
    // The focus that the press gives is then not heard.
    assert!(!send(&mut app, root, ViewEvent::Focus(third)));

    assert_eq!(state(&app), (Some(0), Some(2)));
    assert!(log.borrow().is_empty());
}

#[test]
fn a_focus_moves_the_stop_and_selects_only_on_request() {
    for activate_on_focus in [false, true] {
        let log = Log::default();
        let mut app = Mikui::new().child(three(&log).activate_on_focus(activate_on_focus));
        let root = wrapper(&app);
        let trigger = reading(&app).triggers[2];
        assert!(send(&mut app, root, ViewEvent::Focus(trigger)));
        let selected = if activate_on_focus { 2 } else { 0 };
        assert_eq!(state(&app), (Some(selected), Some(2)));
        assert_eq!(log.borrow().len(), usize::from(activate_on_focus));
        // The move that the model asks for does not come back.
        key(&mut app, 2, "Home");
        let first = reading(&app).triggers[0];
        assert!(!send(&mut app, root, ViewEvent::Focus(first)));
    }
}

#[test]
fn on_change_is_called_once_for_a_click_a_key_and_select() {
    let log = Log::default();
    let mut app = Mikui::new().child(three(&log));
    assert!(click(&mut app, 1));
    assert_eq!(*log.borrow(), [1]);
    click(&mut app, 1);
    key(&mut app, 1, "Enter");
    assert_eq!(*log.borrow(), [1], "nothing changed");
    key(&mut app, 1, "ArrowRight");
    key(&mut app, 2, "Enter");
    assert_eq!(*log.borrow(), [1, 2]);
    let root = wrapper(&app);
    let action = select(app.tree_mut(), root, 0).unwrap();
    assert!(app
        .tree()
        .binding::<ViewResponse>(root)
        .unwrap()
        .take_notification()
        .is_none());
    app.tree_mut().fire_action(action);
    assert_eq!(*log.borrow(), [1, 2, 0]);
}

#[test]
fn a_disabled_tab_takes_no_click_but_holds_the_stop() {
    let mut app = Mikui::new().child(
        Tabs::new()
            .item(TabItem::new("A"))
            .item(TabItem::new("B").disabled(true)),
    );
    assert!(!click(&mut app, 1));
    assert_eq!(state(&app), (Some(0), Some(0)));
    assert!(key(&mut app, 0, "ArrowRight"));
    assert!(key(&mut app, 1, "Enter"));
    assert_eq!(state(&app), (Some(0), Some(1)));
    let trigger = reading(&app).triggers[1];
    assert!(ViewInput::may_focus(app.tree(), trigger));
}

#[test]
fn a_disabled_group_takes_nothing_and_its_panels_keep_working() {
    let pressed = Rc::new(Cell::new(false));
    let seen = Rc::clone(&pressed);
    let mut app = Mikui::new().child(
        Tabs::new()
            .tab("A", Button::new("go").on_press(move || seen.set(true)))
            .tab("B", View::new())
            .disabled(true),
    );
    let root = wrapper(&app);
    let reading = reading(&app);
    assert_eq!(attribute(&app, root, "aria-disabled"), None);
    assert_eq!((reading.disabled, reading.tab_stop), (true, None));
    for &trigger in &reading.triggers {
        assert_eq!(attribute(&app, trigger, "tabindex").unwrap(), "-1");
        assert_eq!(attribute(&app, trigger, "aria-disabled").unwrap(), "true");
        assert!(!ViewInput::may_focus(app.tree(), trigger));
        assert_eq!(ViewInput::owner(app.tree(), trigger, false), None);
    }
    assert!(!click(&mut app, 1));
    assert!(!key(&mut app, 0, "Shift+Home"));
    let panel = panels(&app)[0];
    let button = app.tree().get(panel).unwrap().children[0];
    assert!(!app.tree().inherits_disabled(button));
    let NodeKind::Button(props) = &app.tree().get(button).unwrap().kind else {
        panic!("a button")
    };
    let action = props.on_press.unwrap();
    app.tree_mut().fire_action(action);
    assert!(pressed.get());
}

#[test]
fn a_key_in_a_nested_tabs_does_not_move_the_outer_one() {
    let mut app = Mikui::new().child(
        Tabs::new()
            .tab("A", three(&Log::default()))
            .tab("B", View::new()),
    );
    let outer = wrapper(&app);
    let panel = panels(&app)[0];
    let inner = app.tree().get(panel).unwrap().children[0];
    let trigger = read(app.tree(), inner).unwrap().triggers[0];
    assert_eq!(ViewInput::owner(app.tree(), trigger, false), Some(inner));
    assert!(!send(
        &mut app,
        outer,
        ViewEvent::Key(trigger, "ArrowRight")
    ));
    assert!(send(&mut app, inner, ViewEvent::Key(trigger, "ArrowRight")));
    assert_eq!(state(&app), (Some(0), Some(0)));
    assert_eq!(read(app.tree(), inner).unwrap().tab_stop, Some(1));
}

#[test]
fn only_the_wrapper_the_list_and_the_triggers_name_a_tabs() {
    let app = Mikui::new().child(Tabs::new().tab("A", Text::new("in")));
    let reading = reading(&app);
    let root = wrapper(&app);
    let panel = reading.panels[0].unwrap();
    let text = app.tree().get(panel).unwrap().children[0];
    for (id, found) in [
        (root, Some(TabsPart::Root)),
        (reading.list, Some(TabsPart::List)),
        (reading.triggers[0], Some(TabsPart::Trigger)),
        (panel, Some(TabsPart::Panel)),
        (text, None),
    ] {
        assert_eq!(part(app.tree(), id), found);
        let named = found.is_some_and(|part| part != TabsPart::Panel);
        assert_eq!(root_of(app.tree(), id), named.then_some(root));
        assert_eq!(read(app.tree(), id).is_some(), named);
    }
}

#[test]
fn labels_cannot_be_selected_and_panel_text_can() {
    for disabled in [false, true] {
        let app = Mikui::new().child(
            View::new().selectable(true).child(
                Tabs::new()
                    .tab("A", Text::new("in"))
                    .item(TabItem::new("B").disabled(true))
                    .disabled(disabled),
            ),
        );
        let container = wrapper(&app);
        let tabs = app.tree().get(container).unwrap().children[0];
        let panel = read(app.tree(), tabs).unwrap().panels[0].unwrap();
        let selectable =
            crate::interaction::InteractionState::default().selectable_texts(app.tree(), container);
        let text = app.tree().get(panel).unwrap().children[0];
        assert_eq!(selectable, [text], "disabled: {disabled}");
    }
}

/// The classes of the texts say the measured size, line and weight.
#[test]
fn texts_have_the_measured_size_and_weight() {
    use mikui_runtime::style::TextSize;
    use mikui_style::measured::shadcn_nova::{tabs, tabs_trigger};
    let app = Mikui::new().child(Tabs::new().tab("A", Text::new("in")));
    let reading = reading(&app);
    let label = app.tree().get(reading.triggers[0]).unwrap().children[0];
    let label = &app.tree().get(label).unwrap().resolved;
    let panel = app.tree().get(reading.panels[0].unwrap()).unwrap().children[0];
    let panel = &app.tree().get(panel).unwrap().resolved;
    // `text-sm` is 14px on a line of 20px.
    assert_eq!(
        (tabs_trigger::ROOT_FONT_SIZE, tabs_trigger::ROOT_LINE_HEIGHT),
        (14., 20.)
    );
    assert_eq!((tabs::PANEL_FONT_SIZE, tabs::PANEL_LINE_HEIGHT), (14., 20.));
    assert_eq!(label.text_size, Some(TextSize::Sm));
    assert_eq!(panel.text_size, Some(TextSize::Sm));
    assert_eq!(tabs_trigger::ROOT_FONT_WEIGHT, 500.);
    assert!(label.font_medium && !panel.font_medium);
}
