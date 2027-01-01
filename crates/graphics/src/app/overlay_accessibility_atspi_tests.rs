//! What AT-SPI is told of each element with an overlay open (#1339), as the
//! portable translation hands it to the bridge. The bus side of it is tested on
//! Linux, by `linux_accessibility/bridge_tests.c`.

use super::*;
use crate::app::atspi_mapping::{
    flag, nodes, Choose, Node, Role, Told, CHOOSE_MASK, DESELECT_SHIFT,
};
use crate::app::retained_accessibility::elements::{self, Shown};
use mikui_core::headless::toast::ToastVariant;
use mikui_runtime::view_geometry::ElementAttributes;

type Frame = (Vec<Node>, Vec<Shown<NativeNodeId>>);

/// One frame as the Linux host makes it, presented or not.
fn frame(owner: &mut Owner, surface: Surface, presented: bool) -> Option<Frame> {
    let frame = owner.turn(
        surface,
        || {},
        |_| {},
        |_| presented,
        |snapshot, walk, _, providers| {
            let frame = nodes(snapshot, walk, providers, surface, "Title", true, None);
            (frame, elements::shown(snapshot, &providers.details))
        },
    );
    if frame.is_some() {
        let providers = &owner.published.as_ref().unwrap().providers;
        owner.inbox.lock().unwrap().publish(providers);
    }
    frame
}

/// A presented frame, after what its window was told before.
fn told(owner: &mut Owner, surface: Surface, clients: &mut Told) -> Vec<Node> {
    let (mut nodes, shown) = frame(owner, surface, true).expect("published");
    clients.apply(&mut nodes, shown);
    nodes
}

fn named<'a>(nodes: &'a [Node], name: &str) -> &'a Node {
    nodes
        .iter()
        .find(|node| node.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn of_role(nodes: &[Node], role: Role) -> &Node {
    nodes
        .iter()
        .find(|node| node.role == role)
        .unwrap_or_else(|| panic!("no {role:?}"))
}

fn press(owner: &Owner, node: &Node) {
    assert!(request(owner, node.element, NativeAction::Press));
}

fn line(nodes: &[Node], node: &Node) -> String {
    let other = |id: u64| {
        let node = nodes.iter().find(|node| node.id == id).expect("published");
        format!("{:?}:{}", node.role, or_dash(&node.name))
    };
    let mut depth = 0;
    let mut above = node.parent;
    while above != 0 {
        above = nodes.iter().find(|node| node.id == above).unwrap().parent;
        depth += 1;
    }
    let mut out = format!("{}{:?}", "  ".repeat(depth), node.role);
    if !node.name.is_empty() {
        write!(out, " {:?}", node.name).unwrap();
    }
    for (bit, state) in [
        (flag::EXPANDABLE, "expandable"),
        (flag::EXPANDED, "expanded"),
        (flag::HAS_POPUP, "has-popup"),
        (flag::CHECKABLE, "checkable"),
        (flag::CHECKED, "checked"),
        (flag::SELECTABLE, "selectable"),
        (flag::SELECTED, "selected"),
        (flag::MODAL, "modal"),
        (flag::MULTISELECTABLE, "multiselectable"),
        (flag::LIST, "[selection]"),
        (flag::EDITABLE, "editable"),
        (flag::READ_ONLY, "read-only"),
        (flag::SINGLE_LINE, "single-line"),
        (flag::MULTI_LINE, "multi-line"),
        (flag::SELECTABLE_TEXT, "selectable-text"),
    ] {
        if node.flags & bit != 0 {
            write!(out, " {state}").unwrap();
        }
    }
    for (holds, state) in [
        (node.disabled, "disabled"),
        (node.press, "[action]"),
        (node.focused, "focused"),
    ] {
        if holds {
            write!(out, " {state}").unwrap();
        }
    }
    if node.level != 0 {
        write!(out, " level={}", node.level).unwrap();
    }
    if let Some(text) = &node.text {
        write!(out, " text={:?}", text.shown).unwrap();
    }
    if let Some(value) = &node.value {
        write!(out, " valuetext={value:?}").unwrap();
    }
    if let Some(id) = node.controls {
        write!(out, " controller-for={}", other(id)).unwrap();
    }
    for &id in &node.described_by {
        write!(out, " described-by={}", other(id)).unwrap();
    }
    if let Some(id) = node.labelled_by {
        write!(out, " labelled-by={}", other(id)).unwrap();
    }
    out
}

fn or_dash(name: &str) -> &str {
    if name.is_empty() {
        "-"
    } else {
        name
    }
}

/// Role, states, attributes, relations and focus of every object of each listed
/// overlay, opened through its own input.
#[test]
fn each_listed_overlay_is_told_as_it_is() {
    let mut said = String::new();
    each_overlay(|name, mut owner, surface| {
        let (nodes, _) = frame(&mut owner, surface, true).unwrap();
        writeln!(said, "== {name}").unwrap();
        for node in nodes.iter().skip(1) {
            writeln!(said, "{}", line(&nodes, node)).unwrap();
        }
        // The window holds the focus itself when no element does.
        let focused: Vec<_> = nodes.iter().filter(|node| node.focused).collect();
        assert_eq!(focused.len(), 1, "{name}");
    });
    let expected = include_str!("overlay_accessibility_atspi_expected.txt");
    if !said.lines().eq(expected.lines()) {
        println!("{said}");
        for (number, (said, expected)) in said.lines().zip(expected.lines()).enumerate() {
            assert_eq!(said, expected, "line {}", number + 1);
        }
        panic!("the listing has another length");
    }
}

/// The C table of roles has the roles of the enum, in its order, under the
/// names libatspi gives them; its flags are the bits of `flag`.
#[test]
fn the_bridge_reads_the_roles_and_flags_the_translation_writes() {
    let bridge = include_str!("linux_accessibility/bridge.c");
    let table = bridge
        .split_once("} roles[] = {")
        .and_then(|(_, rest)| rest.split_once("};"))
        .expect("the role table")
        .0;
    let entries: Vec<_> = table
        .lines()
        .filter_map(|line| {
            let entry = line.trim().strip_prefix("{ ATSPI_ROLE_")?;
            let (constant, name) = entry.split_once(", \"")?;
            Some((constant, name.strip_suffix("\" },")?))
        })
        .collect();
    let roles = [
        (Role::Frame, "FRAME", "frame"),
        (Role::Panel, "PANEL", "panel"),
        (Role::Label, "LABEL", "label"),
        (Role::Button, "PUSH_BUTTON", "push button"),
        (Role::ProgressBar, "PROGRESS_BAR", "progress bar"),
        (Role::Menu, "MENU", "menu"),
        (Role::MenuBar, "MENU_BAR", "menu bar"),
        (Role::MenuItem, "MENU_ITEM", "menu item"),
        (Role::CheckMenuItem, "CHECK_MENU_ITEM", "check menu item"),
        (Role::RadioMenuItem, "RADIO_MENU_ITEM", "radio menu item"),
        (Role::ListBox, "LIST_BOX", "list box"),
        (Role::ListItem, "LIST_ITEM", "list item"),
        (Role::ComboBox, "COMBO_BOX", "combo box"),
        (Role::Dialog, "DIALOG", "dialog"),
        (Role::Alert, "ALERT", "alert"),
        (Role::ToolTip, "TOOL_TIP", "tool tip"),
        (Role::Link, "LINK", "link"),
        (Role::Landmark, "LANDMARK", "landmark"),
        (Role::Notification, "NOTIFICATION", "notification"),
        (Role::StatusBar, "STATUS_BAR", "status bar"),
        (Role::Heading, "HEADING", "heading"),
        (Role::Image, "IMAGE", "image"),
        (Role::Entry, "ENTRY", "entry"),
        (Role::PasswordText, "PASSWORD_TEXT", "password text"),
        (Role::Slider, "SLIDER", "slider"),
        (Role::PageTab, "PAGE_TAB", "page tab"),
        (Role::PageTabList, "PAGE_TAB_LIST", "page tab list"),
    ];
    assert_eq!(entries.len(), roles.len());
    for (index, ((role, constant, name), entry)) in roles.into_iter().zip(entries).enumerate() {
        assert_eq!(role as usize, index, "{role:?}");
        assert_eq!(entry, (constant, name), "{role:?}");
    }
    for (name, bit) in [
        ("EXPANDABLE", flag::EXPANDABLE),
        ("EXPANDED", flag::EXPANDED),
        ("HAS_POPUP", flag::HAS_POPUP),
        ("CHECKABLE", flag::CHECKABLE),
        ("CHECKED", flag::CHECKED),
        ("SELECTABLE", flag::SELECTABLE),
        ("SELECTED", flag::SELECTED),
        ("MODAL", flag::MODAL),
        ("MULTISELECTABLE", flag::MULTISELECTABLE),
        ("LIST", flag::LIST),
        ("SELECTION_CHANGED", flag::SELECTION_CHANGED),
    ] {
        let declared = format!(" {name} = 1u << {},", bit.trailing_zeros());
        let first = format!("    {name} = 1u << {},", bit.trailing_zeros());
        assert!(
            bridge.contains(&declared) || bridge.contains(&first),
            "{name}"
        );
    }
    // Both decisions of a child travel in one number.
    for declared in [
        format!("enum {{ CHOOSE_MASK = {CHOOSE_MASK}, DESELECT_SHIFT = {DESELECT_SHIFT} }};"),
        "enum { CHOOSE_REFUSE, CHOOSE_NOTHING, CHOOSE_PRESS };".to_owned(),
    ] {
        assert!(bridge.contains(&declared), "{declared}");
    }
    let order = [Choose::Refuse, Choose::Nothing, Choose::Press].map(|choose| choose as u32);
    assert_eq!(order, [0, 1, 2]);
    assert!(order.iter().all(|&choose| choose <= CHOOSE_MASK));
    const { assert!(CHOOSE_MASK < 1 << DESELECT_SHIFT) };
}

#[test]
fn select_child_presses_only_a_row_that_is_not_chosen() {
    let (mut owner, surface) = owner_of(native_select());
    let (nodes, _) = frame(&mut owner, surface, true).unwrap();
    for (name, choose) in [
        ("Apple", Choose::Nothing),
        ("Plum", Choose::Press),
        ("Mango", Choose::Refuse),
    ] {
        assert_eq!(named(&nodes, name).choose, choose, "{name}");
    }
    // What is not a row of a list cannot be chosen this way.
    assert_eq!(named(&nodes, "After").choose, Choose::Refuse);
}

/// A new or changed live region is announced once, and none when the window is
/// new. A frame that was not presented tells nothing.
#[test]
fn a_live_region_is_announced_by_the_frames_that_change_it() {
    for (alert, politeness) in [(false, 1), (true, 2)] {
        let app = rest(ToastViewport::default());
        if alert {
            let mount = mount(&app);
            let core = app.borrow().core().unwrap().clone();
            core.borrow_mut()
                .tree_mut()
                .set_presentation(mount, ElementAttributes(vec![("role", "alert".into())]));
        }
        push(&app, "Already there");
        read(&app);
        let (mut owner, surface) = owner_of(app);
        let mut clients = Told::default();
        let announced = |nodes: &[Node]| {
            let mut said: Vec<_> = nodes
                .iter()
                .filter(|node| node.announce != 0)
                .map(|node| (node.name.clone(), node.role, node.announce))
                .collect();
            said.sort_by(|a, b| a.0.cmp(&b.0));
            said
        };
        let first = told(&mut owner, surface, &mut clients);
        assert_eq!(announced(&first), []);
        assert_eq!(announced(&told(&mut owner, surface, &mut clients)), []);

        let role = if alert {
            Role::Notification
        } else {
            Role::StatusBar
        };
        let failed = owner.turn(
            surface,
            || {},
            |app| {
                let mount = app
                    .toasts
                    .stacks()
                    .first()
                    .map(|stack| stack.mount)
                    .expect("a viewport");
                app.push_toast(mount, ToastVariant::Success, "Saved", None)
                    .expect("a toast");
            },
            |_| false,
            |_, _, _, _| (),
        );
        assert!(failed.is_none());
        // Withdrawn, then tried again.
        assert!(frame(&mut owner, surface, false).is_none());
        let next = told(&mut owner, surface, &mut clients);
        assert_eq!(announced(&next), [("Saved".to_owned(), role, politeness)]);
        assert_eq!(announced(&told(&mut owner, surface, &mut clients)), []);
    }
}

/// The nodes a frame says have another choice.
fn changed(nodes: &[Node]) -> Vec<Role> {
    nodes
        .iter()
        .filter(|node| node.flags & flag::SELECTION_CHANGED != 0)
        .map(|node| node.role)
        .collect()
}

#[test]
fn a_changed_choice_is_told_on_the_list_or_else_on_the_control() {
    // A Select closes its list with the choice.
    let (mut owner, surface) = owner_of(select_open(|| {}));
    let mut clients = Told::default();
    let open = told(&mut owner, surface, &mut clients);
    assert_eq!(changed(&open), []);
    press(&owner, named(&open, "Two"));
    let closed = told(&mut owner, surface, &mut clients);
    assert_eq!(changed(&closed), [Role::ComboBox]);
    assert_eq!(
        of_role(&closed, Role::ComboBox).value.as_deref(),
        Some("Two")
    );
    assert_eq!(changed(&told(&mut owner, surface, &mut clients)), []);

    // A list of several stays open.
    let app = rest(
        fruit().appearance(mikui_core::components::combobox::ComboboxAppearance {
            multiple: true,
            ..Default::default()
        }),
    );
    open_combo(&app);
    read(&app);
    let (mut owner, surface) = owner_of(app);
    let mut clients = Told::default();
    let mut nodes = told(&mut owner, surface, &mut clients);
    assert!(of_role(&nodes, Role::ListBox).flags & flag::MULTISELECTABLE != 0);
    for name in ["Apple", "Banana", "Apple"] {
        press(&owner, named(&nodes, name));
        nodes = told(&mut owner, surface, &mut clients);
        assert_eq!(changed(&nodes), [Role::ListBox], "{name}");
    }
}

/// The paint ranks the bridge takes a point with put a popup above the page.
#[test]
fn the_topmost_object_under_a_row_is_the_row() {
    let (mut owner, surface) = owner_of(dropdown_open(|| {}));
    let (nodes, _) = frame(&mut owner, surface, true).unwrap();
    let row = named(&nodes, "More");
    let [x, y, width, height] = row.bounds.map(f64::from);
    let placed = nodes.iter().map(|node| {
        let [left, top, wide, high] = node.bounds.map(f64::from);
        (node, [left, top, left + wide, top + high], node.rank)
    });
    let top = elements::topmost(placed, x + width / 2., y + height / 2.).expect("an object");
    assert_eq!(top.id, row.id);
}

/// What each object of an open overlay says, without its place in the tree.
fn said(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .skip(1)
        .map(|node| line(nodes, node).trim_start().to_owned())
        .collect()
}

#[test]
fn a_radio_row_is_checked_when_it_is_chosen() {
    let app = rest(DropdownMenu::new(Button::new("Menu")).entries([
        MenuEntry::new("Small").radio("size", true),
        MenuEntry::new("Large").radio("size", false),
        MenuEntry::new("Ticked").checkbox(true),
    ]));
    click_on(&app, |app| button(app, "Menu"));
    read(&app);
    let (mut owner, surface) = owner_of(app);
    let (nodes, _) = frame(&mut owner, surface, true).expect("published");
    let said = said(&nodes);
    for row in [
        "RadioMenuItem \"Small\" checkable checked [action] focused",
        "RadioMenuItem \"Large\" checkable [action]",
        "CheckMenuItem \"Ticked\" checkable checked [action]",
    ] {
        assert!(said.iter().any(|line| line == row), "{row}: {said:#?}");
    }
}

#[test]
fn a_list_of_several_choices_is_multiselectable() {
    let app = rest(
        fruit().appearance(mikui_core::components::combobox::ComboboxAppearance {
            multiple: true,
            ..Default::default()
        }),
    );
    open_combo(&app);
    read(&app);
    let (mut owner, surface) = owner_of(app);
    let (nodes, _) = frame(&mut owner, surface, true).expect("published");
    press(&owner, named(&nodes, "Apple"));
    frame(&mut owner, surface, true).expect("published");
    let (nodes, _) = frame(&mut owner, surface, true).expect("published");
    let list = of_role(&nodes, Role::ListBox);
    assert_ne!(list.flags & flag::MULTISELECTABLE, 0);
    let apple = named(&nodes, "Apple");
    assert_ne!(apple.flags & flag::SELECTED, 0);
    assert_eq!(apple.choose, Choose::Nothing);
    // A second choice is added, not put in place of the first.
    let banana = named(&nodes, "Banana");
    assert_eq!(banana.flags & flag::SELECTED, 0);
    assert_eq!(banana.choose, Choose::Press);
}

/// A deselecting method presses only a chosen row of a list of several, is
/// refused where one choice must stay and holds already for a row that is not
/// chosen.
#[test]
fn a_row_is_deselected_only_where_its_list_holds_several() {
    let (mut owner, surface) = owner_of(native_select());
    let (nodes, _) = frame(&mut owner, surface, true).unwrap();
    for (name, deselect) in [
        ("Apple", Choose::Refuse),
        ("Plum", Choose::Nothing),
        // Disabled.
        ("Mango", Choose::Refuse),
        ("After", Choose::Refuse),
    ] {
        assert_eq!(named(&nodes, name).deselect, deselect, "{name}");
    }

    let app = rest(
        fruit().appearance(mikui_core::components::combobox::ComboboxAppearance {
            multiple: true,
            ..Default::default()
        }),
    );
    open_combo(&app);
    read(&app);
    let (mut owner, surface) = owner_of(app);
    let (nodes, _) = frame(&mut owner, surface, true).expect("published");
    press(&owner, named(&nodes, "Apple"));
    frame(&mut owner, surface, true).expect("published");
    let (nodes, _) = frame(&mut owner, surface, true).expect("published");
    let apple = named(&nodes, "Apple");
    assert_eq!(apple.deselect, Choose::Press);
    assert_eq!(named(&nodes, "Banana").deselect, Choose::Nothing);
    assert_eq!(
        apple.choices(),
        Choose::Nothing as u32 | (Choose::Press as u32) << DESELECT_SHIFT
    );
}
