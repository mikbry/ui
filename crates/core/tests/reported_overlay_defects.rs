//! Tests for reported overlay defects; each is either a regression test or marked confirmed.
use std::{cell::Cell, rc::Rc};

use mikui_core::{geometry::*, prelude::*};
use mikui_runtime::NodeId;

fn n(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}

fn panel() -> Rect {
    Rect::new(Point::new(20.0, 20.0), Size::new(200.0, 100.0))
}

fn host() -> DialogOpenReason {
    DialogOpenReason::Programmatic { return_focus: None }
}

const PARENT: u32 = 1;
const BUTTON: u32 = 2;
const CHILD: u32 = 3;
const CHILD_CONTENT: u32 = 4;

/// Parent dialog owning `BUTTON`, with a child dialog opened from that button.
fn open_parent_and_child() -> (OverlayStack, Dialog, Dialog) {
    let mut stack = OverlayStack::new();
    let mut parent = Dialog::new(n(PARENT));
    let mut child = Dialog::new(n(CHILD));
    parent
        .open(&mut stack, host(), panel(), vec![n(BUTTON)], |_| true)
        .unwrap();
    child
        .open(
            &mut stack,
            DialogOpenReason::Trigger(n(BUTTON)),
            panel(),
            vec![n(CHILD_CONTENT)],
            |_| true,
        )
        .unwrap();
    (stack, parent, child)
}

#[test]
fn dialog_trigger_always_eligible_receives_focus_on_close() {
    let (mut stack, parent, mut child) = open_parent_and_child();
    assert!(parent.refresh(&mut stack, panel(), vec![n(BUTTON)], |_| true));
    assert!(child.refresh(&mut stack, panel(), vec![n(CHILD_CONTENT)], |_| true));
    let closed = child
        .close(&mut stack, DialogCloseRequest::Escape, |_| true)
        .unwrap();
    assert_eq!(closed.refocus, Some(n(BUTTON)));
}

#[test]
#[ignore = "confirmed, fixed by a later change"]
fn dialog_trigger_ineligible_for_one_refresh_still_receives_focus_on_close() {
    let (mut stack, parent, mut child) = open_parent_and_child();
    // The button is ineligible for one refresh of the parent...
    assert!(parent.refresh(&mut stack, panel(), vec![n(BUTTON)], |id| id != n(BUTTON)));
    assert!(child.refresh(&mut stack, panel(), vec![n(CHILD_CONTENT)], |_| true));
    // ...then eligible again.
    assert!(parent.refresh(&mut stack, panel(), vec![n(BUTTON)], |_| true));
    assert!(child.refresh(&mut stack, panel(), vec![n(CHILD_CONTENT)], |_| true));
    let closed = child
        .close(&mut stack, DialogCloseRequest::Escape, |_| true)
        .unwrap();
    assert_eq!(closed.refocus, Some(n(BUTTON)));
}

type Counting = (Dropdown, Rc<Cell<Option<usize>>>, Rc<Cell<u32>>);

fn counting_dropdown() -> Counting {
    let last = Rc::new(Cell::new(None));
    let calls = Rc::new(Cell::new(0));
    let (l, c) = (last.clone(), calls.clone());
    let dropdown = Dropdown::builder()
        .item("Delete")
        .on_select(move |i| {
            l.set(Some(i));
            c.set(c.get() + 1);
        })
        .build();
    (dropdown, last, calls)
}

#[test]
#[ignore = "confirmed, fixed by a later change"]
fn closed_dropdown_does_not_select_on_enter() {
    let (mut dropdown, last, calls) = counting_dropdown();
    assert!(!dropdown.is_open());
    dropdown.handle_key_down("Enter");
    assert_eq!(calls.get(), 0, "on_select fired with {:?}", last.get());
}

#[test]
#[ignore = "confirmed, fixed by a later change"]
fn closed_dropdown_does_not_select_on_space() {
    let (mut dropdown, last, calls) = counting_dropdown();
    assert!(!dropdown.is_open());
    dropdown.handle_key_down(" ");
    assert_eq!(calls.get(), 0, "on_select fired with {:?}", last.get());
}

#[test]
#[ignore = "confirmed, fixed by a later change"]
fn closed_combobox_does_not_select_on_enter() {
    let calls = Rc::new(Cell::new(0u32));
    let c = calls.clone();
    let mut combobox = Combobox::builder()
        .item("Apple")
        .item("Banana")
        .on_select(move |_| c.set(c.get() + 1))
        .build();
    assert!(!combobox.is_open());
    combobox.handle_key_down("Enter");
    let (value, fired) = (combobox.value(), calls.get());
    assert!(
        value.is_none() && fired == 0,
        "closed combobox: value {value:?}, on_select calls {fired}"
    );
}
