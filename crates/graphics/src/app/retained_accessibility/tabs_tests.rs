use super::tests::{find, generation, SIZE};
use super::*;
use crate::WgpuRendererRegistry;
use mikui_core::components::{Mikui, TabItem, Tabs, Text};
use mikui_runtime::AccessRole;
use std::cell::RefCell;

type Log = Rc<RefCell<Vec<usize>>>;

fn owner_of(app: Mikui) -> Owner {
    Owner::new(WgpuApp::with_app_tree(
        app,
        WgpuRendererRegistry::with_defaults(),
    ))
    .unwrap()
}

/// Account is given as selected, Billing is disabled.
fn tabs(selected: usize, disabled: bool, log: &Log) -> Owner {
    let log = Rc::clone(log);
    let tabs = Tabs::new()
        .item(TabItem::new("Account").content(Text::new("Your account")))
        .item(
            TabItem::new("Billing")
                .content(Text::new("Your bills"))
                .disabled(true),
        )
        .item(TabItem::new("Team").content(Text::new("Your team")))
        .default_selected(selected)
        .disabled(disabled)
        .on_change(move |at| log.borrow_mut().push(at));
    owner_of(Mikui::new().child(tabs))
}

fn frame(owner: &mut Owner) -> NativeSnapshot {
    // Tall enough for the footer of a message scroller to be painted.
    let size = Surface {
        height: 1600,
        ..SIZE
    };
    let snapshot = owner
        .turn(
            size,
            || {},
            |_| {},
            |_| true,
            |snapshot, _, _, _| snapshot.clone(),
        )
        .unwrap();
    let published = owner.published.as_ref().unwrap();
    owner.inbox.lock().unwrap().publish(&published.providers);
    snapshot
}

/// Each element of the list and the panels: role, name, then whether it is
/// disabled, takes focus and can be pressed.
fn said(snapshot: &NativeSnapshot) -> Vec<(AccessRole, String, bool, bool, bool)> {
    snapshot
        .iter()
        .filter(|node| {
            matches!(
                node.role,
                AccessRole::TabList
                    | AccessRole::Tab(_)
                    | AccessRole::TabPanel
                    | AccessRole::StaticText
            )
        })
        .map(|node| {
            (
                node.role,
                node.name.clone().unwrap_or_default(),
                node.disabled,
                node.actions.contains(&NativeAction::Focus),
                node.actions.contains(&NativeAction::Press),
            )
        })
        .collect()
}

fn expected(selected: usize) -> Vec<(AccessRole, String, bool, bool, bool)> {
    let tab = |at, name: &str, disabled: bool| {
        let role = AccessRole::Tab(at == selected);
        (role, name.to_owned(), disabled, true, !disabled)
    };
    let (name, text) =
        [("Account", "Your account"), ("", ""), ("Team", "Your team")][selected].to_owned();
    vec![
        (AccessRole::TabList, String::new(), false, false, false),
        tab(0, "Account", false),
        tab(1, "Billing", true),
        tab(2, "Team", false),
        (AccessRole::TabPanel, name.to_owned(), false, true, false),
        (AccessRole::StaticText, text.to_owned(), false, false, false),
    ]
}

/// Ask for `action` on the element named `name`; whether it was offered.
fn ask(owner: &mut Owner, name: &str, action: NativeAction) -> bool {
    let snapshot = frame(owner);
    let id = find(&snapshot, name);
    let target = owner.published.as_ref().unwrap().providers.ids[&id];
    let offered = owner
        .inbox
        .lock()
        .unwrap()
        .enqueue(&generation(owner), target, action);
    frame(owner);
    offered
}

fn focused(owner: &mut Owner) -> Option<String> {
    let snapshot = frame(owner);
    snapshot.get(snapshot.focus)?.name.clone()
}

#[test]
fn tabs_say_their_role_name_and_state_and_each_label_once() {
    let mut owner = tabs(0, false, &Log::default());
    assert_eq!(said(&frame(&mut owner)), expected(0));
}

#[test]
fn every_tab_takes_focus_and_a_press_selects_only_an_enabled_one() {
    let log = Log::default();
    let mut owner = tabs(0, false, &log);
    assert!(ask(&mut owner, "Billing", NativeAction::Focus));
    assert_eq!(focused(&mut owner).as_deref(), Some("Billing"));
    assert!(!ask(&mut owner, "Billing", NativeAction::Press));
    assert_eq!(said(&frame(&mut owner)), expected(0));
    assert!(log.borrow().is_empty());

    // Not the Tab stop, which is one tab only.
    assert!(ask(&mut owner, "Team", NativeAction::Focus));
    assert_eq!(focused(&mut owner).as_deref(), Some("Team"));
    assert_eq!(said(&frame(&mut owner)), expected(0));
    assert!(ask(&mut owner, "Team", NativeAction::Press));
    assert_eq!(*log.borrow(), [2]);
    // What was kept across the change is what a new tree says.
    assert_eq!(said(&frame(&mut owner)), expected(2));
    let mut fresh = tabs(2, false, &Log::default());
    assert_eq!(said(&frame(&mut owner)), said(&frame(&mut fresh)));
}

/// The role of the element that is said to hold the focus.
fn focused_role(owner: &mut Owner) -> Option<AccessRole> {
    let snapshot = frame(owner);
    snapshot.get(snapshot.focus).map(|node| node.role)
}

#[test]
fn the_shown_panel_is_said_to_hold_the_focus_the_tab_key_gives_it() {
    for disabled in [false, true] {
        let mut owner = tabs(0, disabled, &Log::default());
        frame(&mut owner);
        for _ in 0..if disabled { 1 } else { 2 } {
            owner.app.borrow_mut().apply_tab_press(false);
        }
        assert_eq!(focused_role(&mut owner), Some(AccessRole::TabPanel));
    }
}

#[test]
fn a_disabled_group_offers_neither_focus_nor_press() {
    let mut owner = tabs(0, true, &Log::default());
    for (_, name, disabled, focus, press) in said(&frame(&mut owner))
        .into_iter()
        .filter(|(role, ..)| matches!(role, AccessRole::Tab(_)))
    {
        assert_eq!((disabled, focus, press), (true, false, false), "{name}");
    }
}

#[test]
fn the_linux_objects_are_a_page_tab_list_and_its_page_tabs() {
    use crate::app::atspi_mapping::{self, flag, Role};
    let mut owner = tabs(0, false, &Log::default());
    let snapshot = frame(&mut owner);
    let published = owner.published.as_ref().unwrap();
    let nodes = atspi_mapping::nodes(
        &snapshot,
        &published.walk,
        &published.providers,
        SIZE,
        "",
        true,
        None,
    );
    let of = |role| nodes.iter().filter(move |node| node.role == role);
    assert_eq!(of(Role::PageTabList).count(), 1);
    assert!(of(Role::PageTabList).all(|list| list.flags & flag::LIST != 0));
    let chosen: Vec<_> = of(Role::PageTab)
        .map(|tab| tab.flags & flag::SELECTED != 0)
        .collect();
    assert_eq!(chosen, [true, false, false]);
}

#[test]
fn a_press_on_the_small_tab_list_of_a_message_scroller_selects() {
    use mikui_core::components::MessageScroller;
    use mikui_core::headless::message_scroller::Position;
    let scroller = MessageScroller::new("Thread", "")
        .position_tabs(Position::End)
        .item("one", Text::new("One"));
    let mut owner = owner_of(Mikui::new().child(scroller));
    let states = |snapshot: &NativeSnapshot| {
        said(snapshot)
            .into_iter()
            .filter(|(role, ..)| matches!(role, AccessRole::Tab(_) | AccessRole::TabList))
            .collect::<Vec<_>>()
    };
    let before = states(&frame(&mut owner));
    assert_eq!(before[0].1, "Opening position");
    let other = before
        .iter()
        .find(|(role, ..)| *role == AccessRole::Tab(false))
        .unwrap()
        .1
        .clone();
    assert!(ask(&mut owner, &other, NativeAction::Press));
    let after = states(&frame(&mut owner));
    assert_eq!(after.len(), before.len());
    for (role, name, ..) in &after[1..] {
        assert_eq!(*role, AccessRole::Tab(*name == other), "{name}");
    }
}

#[test]
fn a_newly_selected_tab_is_told_once() {
    use super::elements::{self, Heard, Notice};
    let mut owner = tabs(0, false, &Log::default());
    let mut heard = Heard::default();
    let mut told = |owner: &mut Owner| {
        let snapshot = frame(owner);
        let details = &owner.published.as_ref().unwrap().providers.details;
        let now = elements::shown(&snapshot, details);
        let selected: Vec<_> = heard
            .update(now, |id| snapshot.get(id).is_some(), NativeNodeId::WINDOW)
            .into_iter()
            .filter_map(|notice| match notice {
                Notice::Selected(id) => snapshot.get(id)?.name.clone(),
                _ => None,
            })
            .collect();
        selected
    };
    assert!(told(&mut owner).is_empty());
    assert!(ask(&mut owner, "Team", NativeAction::Press));
    assert_eq!(told(&mut owner), ["Team"]);
    assert!(told(&mut owner).is_empty());
}
