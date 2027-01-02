//! The format of the stored trees, on elements made here. AppKit's
//! accessibility is for the main thread, so these are not libtest tests. The
//! name `format` runs them alone, with no display.

use super::reader::{self, send0, send1, Bool, Id};
use super::rest::pooled;
use super::steps;
use std::ffi::{c_char, CStr};
use std::panic::catch_unwind;

pub const NAME: &str = "format";

const CHECKS: &[(&str, fn())] = &[
    (
        "stored_tree_writes_no_default_answer",
        stored_tree_writes_no_default_answer,
    ),
    (
        "stored_tree_keeps_a_number_apart_from_a_text",
        stored_tree_keeps_a_number_apart_from_a_text,
    ),
    (
        "stored_tree_keeps_an_empty_label_apart_from_a_missing_one",
        stored_tree_keeps_an_empty_label_apart_from_a_missing_one,
    ),
    (
        "stored_tree_counts_order_and_depth",
        stored_tree_counts_order_and_depth,
    ),
    (
        "stored_tree_step_fails_for_two_elements_of_one_name",
        stored_tree_step_fails_for_two_elements_of_one_name,
    ),
    (
        "stored_tree_step_fails_for_a_missing_element",
        stored_tree_step_fails_for_a_missing_element,
    ),
    (
        "stored_tree_writes_no_menu_action_for_a_plain_element",
        stored_tree_writes_no_menu_action_for_a_plain_element,
    ),
    (
        "stored_tree_writes_a_title_and_a_placeholder",
        stored_tree_writes_a_title_and_a_placeholder,
    ),
];

/// Runs every check, on the calling thread. Returns how many ran and how many
/// failed.
pub fn check() -> (usize, usize) {
    let mut failed = 0;
    for (name, check) in CHECKS {
        // SAFETY: called on the main thread. A panic is caught inside the pool,
        // so the pool is drained.
        if unsafe { pooled(|| catch_unwind(check)) }.is_err() {
            println!("test format::{name} ... FAILED");
            failed += 1;
        }
    }
    (CHECKS.len(), failed)
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
}

unsafe fn class(name: &CStr) -> Id {
    objc_getClass(name.as_ptr())
}

unsafe fn element() -> Id {
    send0(class(c"NSAccessibilityElement"), c"new")
}

unsafe fn string(text: &std::ffi::CStr) -> Id {
    send1(class(c"NSString"), c"stringWithUTF8String:", text.as_ptr())
}

/// The line of a fresh element after `set`.
fn line(set: impl FnOnce(Id)) -> String {
    // SAFETY: a fresh element that only this thread sees.
    unsafe {
        let element = element();
        send1::<_, ()>(element, c"setAccessibilityRole:", string(c"AXGroup"));
        send1::<_, ()>(element, c"setAccessibilityEnabled:", Bool::from(true));
        set(element);
        let line = reader::line(element);
        send0::<()>(element, c"release");
        line
    }
}

/// The line without the actions, which the base class answers itself.
fn answers(line: &str) -> &str {
    line.split(" actions=").next().unwrap()
}

fn stored_tree_writes_no_default_answer() {
    assert_eq!(answers(&line(|_| {})), "AXGroup");
}

fn stored_tree_keeps_a_number_apart_from_a_text() {
    let text = line(|element| unsafe {
        send1::<_, ()>(element, c"setAccessibilityValue:", string(c"1"));
    });
    let number = line(|element| unsafe {
        let one: Id = send1(class(c"NSNumber"), c"numberWithInt:", 1i32);
        send1::<_, ()>(element, c"setAccessibilityValue:", one);
    });
    assert_eq!(answers(&text), r#"AXGroup value=text:"1""#);
    assert_eq!(answers(&number), "AXGroup value=number:1");
}

fn stored_tree_keeps_an_empty_label_apart_from_a_missing_one() {
    let empty = line(|element| unsafe {
        send1::<_, ()>(element, c"setAccessibilityLabel:", string(c""));
    });
    assert_eq!(answers(&empty), r#"AXGroup label="""#);
    assert_eq!(answers(&line(|_| {})), "AXGroup");
}

fn stored_tree_counts_order_and_depth() {
    let read = |labels: [&std::ffi::CStr; 2]| {
        // SAFETY: fresh elements that only this thread sees.
        unsafe {
            let root = element();
            let children: Id = send0(class(c"NSMutableArray"), c"array");
            for label in labels {
                let child = element();
                send1::<_, ()>(child, c"setAccessibilityLabel:", string(label));
                send1::<_, ()>(children, c"addObject:", child);
                send0::<()>(child, c"release");
            }
            send1::<_, ()>(root, c"setAccessibilityChildren:", children);
            let tree = reader::tree(root);
            send0::<()>(root, c"release");
            tree.lines()
                .map(|line| answers(line).to_owned())
                .collect::<Vec<_>>()
        }
    };
    let first = read([c"a", c"b"]);
    assert_eq!(first.len(), 2);
    assert!(first[0].ends_with(r#"label="a" disabled"#), "{first:?}");
    assert_ne!(first, read([c"b", c"a"]));
}

/// A root with two buttons named `a`, one named `b` and one without a
/// name, given to `check`.
fn buttons(check: impl FnOnce(Id)) {
    // SAFETY: fresh elements that only this thread sees.
    unsafe {
        let root = element();
        let children: Id = send0(class(c"NSMutableArray"), c"array");
        for label in [Some(c"a"), Some(c"a"), Some(c"b"), None] {
            let child = element();
            send1::<_, ()>(child, c"setAccessibilityRole:", string(c"AXButton"));
            if let Some(label) = label {
                send1::<_, ()>(child, c"setAccessibilityLabel:", string(label));
            }
            send1::<_, ()>(children, c"addObject:", child);
            send0::<()>(child, c"release");
        }
        send1::<_, ()>(root, c"setAccessibilityChildren:", children);
        check(root);
        send0::<()>(root, c"release");
    }
}

fn stored_tree_step_fails_for_two_elements_of_one_name() {
    buttons(|root| {
        let found = unsafe { steps::find(root, "AXButton", "a") };
        assert_eq!(found.unwrap_err(), r#"2 elements are AXButton "a""#);
    });
}

fn stored_tree_step_fails_for_a_missing_element() {
    buttons(|root| unsafe {
        for (role, name) in [("AXButton", "c"), ("AXSlider", "b"), ("AXButton", "#2")] {
            assert!(
                steps::find(root, role, name).is_err(),
                "{role} {name} was found"
            );
        }
        assert!(steps::find(root, "AXButton", "b").is_ok());
        assert!(steps::find(root, "AXButton", "#1").is_ok());
    });
}

fn stored_tree_writes_no_menu_action_for_a_plain_element() {
    assert!(!line(|_| {}).contains("menu"));
}

fn stored_tree_writes_a_title_and_a_placeholder() {
    let line = line(|element| unsafe {
        send1::<_, ()>(element, c"setAccessibilityTitle:", string(c"t"));
        send1::<_, ()>(element, c"setAccessibilityPlaceholderValue:", string(c""));
    });
    assert_eq!(answers(&line), r#"AXGroup title="t" placeholder="""#);
}
