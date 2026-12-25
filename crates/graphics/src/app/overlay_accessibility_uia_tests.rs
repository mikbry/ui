//! What Windows says of each element with an overlay open (#1339), as the
//! portable module decides it. The COM side of it is tested on Windows.

use super::*;
use crate::app::retained_accessibility::elements::{self, Announce, Control, Element};
use crate::app::retained_accessibility::elements::{
    Choice, Heard, Notice, Refusal, Request, Shown,
};

/// The elements of the published frame, each with what was decided for it.
fn elements_of(owner: &Owner, snapshot: &NativeSnapshot) -> Vec<(NativeNode, Element)> {
    let details = &owner.published.as_ref().unwrap().providers.details;
    snapshot
        .iter()
        .skip(1)
        .map(|node| (node.clone(), elements::element(snapshot, details, node)))
        .collect()
}

fn line(snapshot: &NativeSnapshot, node: &NativeNode, element: &Element) -> String {
    let named = |id: NativeNodeId| {
        let node = snapshot.get(id).expect("a published element");
        format!(
            "{:?}:{}",
            elements::control(node.role),
            node.name.as_deref().unwrap_or("-")
        )
    };
    let mut depth = 0;
    let mut above = node.parent;
    while let Some(id) = above.filter(|&id| id != NativeNodeId::WINDOW) {
        above = snapshot.get(id).and_then(|node| node.parent);
        depth += 1;
    }
    let mut out = format!("{}{:?}", "  ".repeat(depth), element.control);
    if let Some(name) = &node.name {
        write!(out, " {name:?}").unwrap();
    }
    if node.disabled {
        out.push_str(" disabled");
    }
    if element.press {
        out.push_str(" invoke");
    }
    if let Some(open) = element.expanded {
        out.push_str(if open { " expanded" } else { " collapsed" });
        if element.stays_open {
            out.push_str(" stays-open");
        }
    }
    if let Some(on) = element.toggled {
        out.push_str(if on { " on" } else { " off" });
    }
    if let Some(chosen) = element.selected {
        out.push_str(if chosen { " selected" } else { " unselected" });
    }
    if let Some(list) = element.selection {
        out.push_str(if list.multiple { " several" } else { " one" });
        if list.required {
            out.push_str(" required");
        }
    }
    if let Some(value) = &element.value {
        write!(out, " value={value:?}").unwrap();
    }
    if let Some(id) = element.controls {
        write!(out, " controls={}", named(id)).unwrap();
    }
    for &id in &element.described_by {
        write!(out, " described_by={}", named(id)).unwrap();
    }
    if let Some(id) = element.labelled_by {
        write!(out, " labelled_by={}", named(id)).unwrap();
    }
    if let Some(id) = element.active {
        write!(out, " active={}", named(id)).unwrap();
    }
    if element.announce != Announce::Off {
        write!(out, " {:?}", element.announce).unwrap();
    }
    out
}

/// Role, patterns, states, value and relations of every element of each listed
/// overlay, opened through its own input.
#[test]
fn each_listed_overlay_says_what_it_is() {
    let mut said = String::new();
    each_overlay(|name, mut owner, surface| {
        let snapshot = turn(&mut owner, surface);
        writeln!(said, "== {name}").unwrap();
        for (node, element) in elements_of(&owner, &snapshot) {
            writeln!(said, "{}", line(&snapshot, &node, &element)).unwrap();
        }
    });
    let expected = include_str!("overlay_accessibility_uia_expected.txt");
    // By lines: a checkout may end them with a carriage return.
    if !said.lines().eq(expected.lines()) {
        println!("{said}");
        for (number, (said, expected)) in said.lines().zip(expected.lines()).enumerate() {
            assert_eq!(said, expected, "line {}", number + 1);
        }
        panic!("the listing has another length");
    }
}

/// Run `form` of the listed overlays in a fresh owner.
fn one(form: &str, run: impl FnOnce(Owner, Surface)) {
    let mut run = Some(run);
    each_overlay(|name, owner, surface| {
        if name == form {
            if let Some(run) = run.take() {
                run(owner, surface);
            }
        }
    });
    assert!(run.is_none(), "no form {form}");
}

fn forms() -> Vec<String> {
    let mut forms = Vec::new();
    each_overlay(|name, _, _| forms.push(name.to_owned()));
    forms.dedup();
    forms
}

/// The triggers of a frame: what says whether it is open.
fn triggers_of(owner: &Owner, snapshot: &NativeSnapshot) -> Vec<(NativeNode, Element)> {
    let mut triggers = elements_of(owner, snapshot);
    triggers.retain(|(_, element)| element.expanded.is_some());
    triggers
}

#[test]
fn expand_and_collapse_run_nothing_where_the_state_already_holds() {
    let mut seen = 0;
    each_overlay(|name, mut owner, surface| {
        let snapshot = turn(&mut owner, surface);
        for (node, element) in triggers_of(&owner, &snapshot) {
            let open = element.expanded.unwrap();
            let request =
                elements::expand(node.disabled, element.press, open, element.stays_open, open);
            let expected = if element.press {
                Request::Nothing
            } else {
                Request::Refuse(Refusal::NotSupported)
            };
            assert_eq!(request, expected, "{name}: {:?}", node.name);
            seen += 1;
        }
    });
    assert!(seen > 20, "{seen}");
}

/// The press that Expand or Collapse runs does change the state, and where it
/// cannot close, Collapse refuses.
#[test]
fn a_trigger_opens_and_closes_as_expand_and_collapse_say() {
    let mut kept = Vec::new();
    let mut ran = 0;
    for form in forms() {
        let mut count = 0;
        one(&form, |mut owner, surface| {
            let snapshot = turn(&mut owner, surface);
            count = triggers_of(&owner, &snapshot)
                .iter()
                .filter(|(_, element)| element.press)
                .count();
        });
        for index in 0..count {
            one(&form, |mut owner, surface| {
                let before = turn(&mut owner, surface);
                let (node, element) = triggers_of(&owner, &before)
                    .into_iter()
                    .filter(|(_, element)| element.press)
                    .nth(index)
                    .expect("the same state");
                let open = element.expanded.unwrap();
                let what = format!("{form}: {:?}", node.name);
                let request_of = elements::expand(false, true, open, element.stays_open, !open);
                // Its provider stays, so that its change can be told.
                let provider = id_of(&owner, node.id);
                assert!(request(&owner, node.id, NativeAction::Press), "{what}");
                turn(&mut owner, surface);
                let after = turn(&mut owner, surface);
                // The trigger of the mobile Sidebar is behind it once open.
                let Some(now) = after.expanded(node.id) else {
                    assert_eq!(form, "sidebar closed", "{what} left");
                    return;
                };
                ran += 1;
                assert_eq!(id_of(&owner, node.id), provider, "{what}");
                if request_of == Request::Press {
                    assert_eq!(now, !open, "{what}");
                } else {
                    assert_eq!(request_of, Request::Refuse(Refusal::Invalid), "{what}");
                    assert!(now, "{what} closed");
                    kept.push(what);
                }
            });
        }
    }
    assert!(ran > 15, "{ran}");
    // A submenu row, and the trigger of a Drawer that is not modal.
    assert_eq!(
        kept,
        ["PlainDrawer: Some(\"Open\")", "submenu: Some(\"More\")"]
    );
}

#[test]
fn a_choice_runs_only_what_the_control_can_do() {
    let choice = Choice {
        disabled: false,
        press: true,
        selected: false,
        multiple: false,
        others: true,
    };
    let (run, nothing) = (Request::Press, Request::Nothing);
    let invalid = Request::Refuse(Refusal::Invalid);
    let results = |choice| {
        [
            elements::select_only(choice),
            elements::add_to_selection(choice),
            elements::remove_from_selection(choice),
        ]
    };
    // One choice at a time.
    assert_eq!(results(choice), [run, invalid, nothing]);
    let first = Choice {
        others: false,
        ..choice
    };
    assert_eq!(results(first), [run, run, nothing]);
    let chosen = Choice {
        selected: true,
        ..first
    };
    assert_eq!(results(chosen), [nothing, nothing, invalid]);
    // Several choices.
    let several = Choice {
        multiple: true,
        ..choice
    };
    assert_eq!(results(several), [invalid, run, nothing]);
    let one_of_several = Choice {
        selected: true,
        ..several
    };
    assert_eq!(results(one_of_several), [invalid, nothing, run]);
    let only = Choice {
        others: false,
        ..one_of_several
    };
    assert_eq!(results(only), [nothing, nothing, run]);
    let disabled = Choice {
        disabled: true,
        press: false,
        ..choice
    };
    assert_eq!(results(disabled), [Request::Refuse(Refusal::NotEnabled); 3]);
    assert_eq!(elements::toggle(false, true), run);
    assert_eq!(
        elements::toggle(true, false),
        Request::Refuse(Refusal::NotEnabled)
    );
}

fn marked_menu() -> App {
    let app = rest(DropdownMenu::new(Button::new("Menu")).entries([
        MenuEntry::new("Small").radio("size", true),
        MenuEntry::new("Large").radio("size", false),
        MenuEntry::new("Huge").radio("size", false).disabled(true),
        MenuEntry::new("Ticked").checkbox(false),
        MenuEntry::new("Locked").checkbox(true).disabled(true),
    ]));
    click_on(&app, |app| button(app, "Menu"));
    read(&app);
    app
}

fn row(owner: &Owner, snapshot: &NativeSnapshot, name: &str) -> (NativeNode, Element) {
    elements_of(owner, snapshot)
        .into_iter()
        .find(|(node, _)| node.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no row {name}"))
}

#[test]
fn checkbox_and_radio_rows_hold_their_marks_also_disabled() {
    let (mut owner, surface) = owner_of(marked_menu());
    let snapshot = turn(&mut owner, surface);
    for (name, control, toggled, selected, disabled) in [
        ("Small", Control::RadioItem, None, Some(true), false),
        ("Large", Control::RadioItem, None, Some(false), false),
        ("Huge", Control::RadioItem, None, Some(false), true),
        ("Ticked", Control::CheckBoxItem, Some(false), None, false),
        ("Locked", Control::CheckBoxItem, Some(true), None, true),
    ] {
        let (node, element) = row(&owner, &snapshot, name);
        assert_eq!(element.control, control, "{name}");
        assert_eq!(element.toggled, toggled, "{name}");
        assert_eq!(element.selected, selected, "{name}");
        assert_eq!(node.disabled, disabled, "{name}");
        assert_eq!(element.press, !disabled, "{name}");
        assert_eq!(node.actions.is_empty(), disabled, "{name}");
    }
    for name in ["Ticked", "Large"] {
        let before = turn(&mut owner, surface);
        let (node, _) = row(&owner, &before, name);
        let provider = id_of(&owner, node.id);
        assert!(request(&owner, node.id, NativeAction::Press), "{name}");
        turn(&mut owner, surface);
        let after = turn(&mut owner, surface);
        // The row keeps its element, so that its change can be told.
        let (same, element) = row(&owner, &after, name);
        assert_eq!(same.id, node.id, "{name}");
        assert_eq!(id_of(&owner, same.id), provider, "{name}");
        assert_eq!(element.toggled.or(element.selected), Some(true), "{name}");
    }
}

/// Run one key through the app's own input.
fn press_key(owner: &mut Owner, surface: Surface, code: KeyCode) -> NativeSnapshot {
    owner
        .turn(
            surface,
            || {},
            |app| {
                let key = PhysicalKey::Code(code);
                if !app.combobox_key(key, false, false) {
                    app.apply_custom_control_key_down(key, false);
                }
            },
            |_| true,
            |_, _, _, _| (),
        )
        .expect("published");
    turn(owner, surface)
}

/// A client keeps the trigger it read: choosing an option changes its value,
/// not its element.
#[test]
fn a_select_trigger_keeps_its_element_across_a_choice() {
    let (mut owner, surface) = owner_of(select_open(|| {}));
    let before = turn(&mut owner, surface);
    let (trigger, element) = triggers_of(&owner, &before).remove(0);
    assert_eq!(element.value.as_deref(), Some("One"));
    let provider = id_of(&owner, trigger.id);
    let (two, _) = row(&owner, &before, "Two");
    assert!(request(&owner, two.id, NativeAction::Press));
    turn(&mut owner, surface);
    let after = turn(&mut owner, surface);
    let (now, element) = triggers_of(&owner, &after).remove(0);
    assert_eq!(now.id, trigger.id);
    assert_eq!(id_of(&owner, now.id), provider);
    assert_eq!(element.value.as_deref(), Some("Two"));
    assert_eq!(element.expanded, Some(false));
}

#[test]
fn a_highlighted_option_is_not_a_chosen_one() {
    let (mut owner, surface) = owner_of(select_open(|| {}));
    turn(&mut owner, surface);
    let snapshot = press_key(&mut owner, surface, KeyCode::ArrowDown);
    let (node, element) = row(&owner, &snapshot, "Two");
    assert_eq!(snapshot.focus, node.id, "highlighted");
    assert_eq!(element.selected, Some(false));
    assert_eq!(row(&owner, &snapshot, "One").1.selected, Some(true));

    let (mut owner, surface) = owner_of(combo_open(|| {}));
    turn(&mut owner, surface);
    let snapshot = press_key(&mut owner, surface, KeyCode::ArrowDown);
    // The focus stays on the editor, which names the highlighted option.
    let editor = snapshot.get(snapshot.focus).expect("focused");
    assert_eq!(editor.role, AccessRole::ComboBox);
    let element = elements::element(
        &snapshot,
        &owner.published.as_ref().unwrap().providers.details,
        editor,
    );
    let (banana, highlighted) = row(&owner, &snapshot, "Banana");
    assert_eq!(element.active, Some(banana.id));
    assert_eq!(highlighted.selected, Some(false));
}

#[test]
fn a_list_of_several_choices_says_so() {
    let app = rest(
        fruit().appearance(mikui_core::components::combobox::ComboboxAppearance {
            multiple: true,
            ..Default::default()
        }),
    );
    open_combo(&app);
    read(&app);
    let (mut owner, surface) = owner_of(app);
    let mut snapshot = turn(&mut owner, surface);
    for name in ["Apple", "Banana"] {
        let (node, _) = row(&owner, &snapshot, name);
        assert!(request(&owner, node.id, NativeAction::Press), "{name}");
        turn(&mut owner, surface);
        snapshot = turn(&mut owner, surface);
    }
    for name in ["Apple", "Banana"] {
        assert_eq!(
            row(&owner, &snapshot, name).1.selected,
            Some(true),
            "{name}"
        );
    }
    let list = elements_of(&owner, &snapshot)
        .into_iter()
        .find_map(|(_, element)| element.selection)
        .expect("a list");
    assert!(list.multiple && !list.required, "{list:?}");
}

type Placed = Vec<(NativeNodeId, [f64; 4], u32)>;

/// One frame with where each element is and how high, in reading order.
fn placed(owner: &mut Owner, surface: Surface) -> (NativeSnapshot, Placed) {
    owner
        .turn(
            surface,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| {
                let mut placed = Vec::new();
                let mut pending = vec![NativeNodeId::WINDOW];
                while let Some(id) = pending.pop() {
                    let node = snapshot.get(id).expect("a child");
                    pending.extend(node.children.iter().rev());
                    if id != NativeNodeId::WINDOW {
                        let rank = providers.details.paint.get(&id).copied().unwrap_or(0);
                        placed.push((id, surface.node_bounds(walk, node), rank));
                    }
                }
                (snapshot.clone(), placed)
            },
        )
        .expect("published")
}

fn holds([x0, y0, x1, y1]: [f64; 4], x: f64, y: f64) -> bool {
    x >= x0 && x < x1 && y >= y0 && y < y1
}

/// At the middle of `above`, where `below` is too, the topmost element is
/// `above` or what it holds.
fn assert_on_top(
    (snapshot, placed): &(NativeSnapshot, Placed),
    above: &str,
    below: Option<AccessRole>,
) {
    let named = |id: NativeNodeId| snapshot.get(id).unwrap().name.as_deref();
    let &(id, [x0, y0, x1, y1], _) = placed
        .iter()
        .find(|&&(id, [x0, _, x1, _], _)| named(id) == Some(above) && x1 > x0)
        .unwrap_or_else(|| panic!("no {above}"));
    let (x, y) = ((x0 + x1) / 2., (y0 + y1) / 2.);
    if let Some(below) = below {
        assert!(
            placed.iter().any(|&(other, rect, _)| {
                other != id && snapshot.get(other).unwrap().role == below && holds(rect, x, y)
            }),
            "{above}: no {below:?} under it"
        );
    }
    let top = elements::topmost(placed.iter().copied(), x, y).expect("an element");
    let above_top = std::iter::successors(Some(top), |&id| snapshot.get(id)?.parent);
    assert!(
        above_top.into_iter().any(|top| top == id),
        "{above}: found {:?}",
        named(top)
    );
}

#[test]
fn the_topmost_element_under_a_point_is_the_painted_one() {
    // A popup over the page.
    let app = dropdown_open(|| {});
    let (mut owner, surface) = owner_of(app);
    let frame = placed(&mut owner, surface);
    assert_on_top(&frame, "More", Some(AccessRole::Menu));
    assert_eq!(elements::topmost(frame.1.iter().copied(), 799., 599.), None);

    // A submenu over its parent, in a window too narrow for them side by side.
    let app = shared_app(
        page(DropdownMenu::new(Button::new("Menu")).entries(counted_entries(|| {}))),
        (200, 180),
    );
    click_on(&app, |app| button(app, "Menu"));
    read(&app);
    let (mut owner, surface) = owner_of(app);
    let before = turn(&mut owner, surface);
    let (more, _) = row(&owner, &before, "More");
    assert!(request(&owner, more.id, NativeAction::Press));
    turn(&mut owner, surface);
    let frame = placed(&mut owner, surface);
    assert_on_top(&frame, "Nested", Some(AccessRole::Menu));

    // A toast over a modal.
    let app = rest(
        View::new()
            .child(
                Drawer::new(Button::new("Open"), "Settings")
                    .side(mikui_core::components::drawer::Edge::Right)
                    .close(Button::new("Done")),
            )
            .child(ToastViewport::default()),
    );
    click_on(&app, |app| button(app, "Open"));
    push(&app, "Saved");
    read(&app);
    let (mut owner, surface) = owner_of(app);
    let frame = placed(&mut owner, surface);
    assert_on_top(&frame, "Dismiss", Some(AccessRole::Dialog));

    // Rows under a scaled Card.
    one("combobox scaled", |mut owner, surface| {
        let frame = placed(&mut owner, surface);
        assert_on_top(&frame, "Banana", Some(AccessRole::ListBox));
    });
}

#[test]
fn a_frame_is_announced_once() {
    let shown = |id: u8, control, name: &str, selected, above: &[u8]| Shown {
        id,
        control,
        name: Some(name.to_owned()),
        announce: match control {
            Control::Alert => Announce::Assertive,
            Control::Status => Announce::Polite,
            _ => Announce::Off,
        },
        selected,
        multiple: false,
        above: above.to_vec(),
    };
    let frame = |message: &str| {
        vec![
            shown(1, Control::Button, "Menu", false, &[]),
            shown(2, Control::Menu, "Menu", false, &[1]),
            shown(3, Control::ListItem, "One", true, &[2, 1]),
            shown(4, Control::Status, message, false, &[]),
        ]
    };
    let mut heard = Heard::default();
    let all = |_| true;
    assert_eq!(
        heard.update(frame("Saved"), all, 0),
        [
            Notice::MenuOpened(2),
            Notice::Selected(3),
            Notice::Announced(4)
        ]
    );
    assert_eq!(heard.update(frame("Saved"), all, 0), []);
    assert_eq!(heard.update(frame("Sent"), all, 0), [Notice::Announced(4)]);
    // The menu closed: its event goes to what held it, or to the root.
    let rest = vec![shown(1, Control::Button, "Menu", false, &[])];
    assert_eq!(
        heard.update(rest.clone(), |id| id == 1, 0),
        [Notice::MenuClosed(1)]
    );
    heard.update(frame("Sent"), all, 0);
    assert_eq!(heard.update(rest, |_| false, 0), [Notice::MenuClosed(0)]);
}

/// A focused control taller than its scroll area covers it after one request,
/// and a second one moves nothing.
#[test]
fn a_tall_control_is_not_moved_back_and_forth() {
    // A button is 36 high: the area that scrolls it is lower than that.
    let mut area = ScrollArea::new().class("h-6");
    for index in 0..10 {
        area = area.child(Text::new(format!("Line {index}")).class("h-8 shrink-0"));
    }
    area = area.child(Button::new("Tall").on_press(|| {}));
    for index in 0..30 {
        area = area.child(Text::new(format!("More {index}")).class("h-8 shrink-0"));
    }
    let app = shared_app(Mikui::new().child(area), WIDE);
    let button = nodes_where(&app.borrow(), |k| matches!(k, NodeKind::Button(_)))[0];
    let page = app.borrow().scroll_area_ids()[0];
    assert!(tab_to(&mut app.borrow_mut(), button));
    read(&app);
    let (mut owner, surface) = owner_of(app);
    let offset = |owner: &mut Owner, scroll: Option<f32>| {
        let seen = Cell::new(0.);
        owner
            .turn(
                surface,
                || {},
                |app| {
                    if let Some(to) = scroll {
                        let now = app.interaction.scroll_offsets.get(&page).copied();
                        app.scroll_area_by(page, to - now.unwrap_or(0.));
                    }
                    let now = app.interaction.scroll_offsets.get(&page).copied();
                    seen.set(now.unwrap_or(0.));
                },
                |_| true,
                |_, _, _, _| (),
            )
            .expect("published");
        seen.get()
    };
    let height = {
        let seen = Cell::new(0.);
        owner
            .turn(
                surface,
                || {},
                |app| seen.set(app.scroll_viewports[&page].rect.size.height),
                |_| true,
                |_, _, _, _| (),
            )
            .expect("published");
        seen.get()
    };
    let focus = |owner: &mut Owner| {
        let snapshot = turn(owner, surface);
        let tall = named_nodes(&snapshot, "Tall")[0];
        assert!(request(owner, tall.id, NativeAction::Focus));
        offset(owner, None)
    };
    // From below the viewport, then from above it.
    offset(&mut owner, Some(200.));
    let from_below = focus(&mut owner);
    assert!(from_below > 200., "{from_below}");
    assert_eq!(focus(&mut owner), from_below);
    assert_eq!(
        offset(&mut owner, Some(from_below + 100.)),
        from_below + 100.
    );
    let from_above = focus(&mut owner);
    // Its bottom now ends the viewport, not its top starting it.
    let shorter_by = 36. - height;
    assert!(shorter_by > 0., "{height}");
    assert_eq!(from_above, from_below + shorter_by);
    assert_eq!(focus(&mut owner), from_above);
    // Covering the viewport already, it stays where it is.
    let covering = from_below + shorter_by / 2.;
    offset(&mut owner, Some(covering));
    assert_eq!(focus(&mut owner), covering);
}
