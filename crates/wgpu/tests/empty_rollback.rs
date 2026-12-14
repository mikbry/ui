#![cfg(not(target_arch = "wasm32"))]

use std::cell::Cell;
use std::rc::Rc;

use mikui_core::components::{
    Accordion, AccordionItem, Button, Card, Checkbox, Collapsible, Component, Empty, LowerToTree,
    Mikui, ScrollArea, Table, TableCell, TableRow, Tabs, View,
};
use mikui_runtime::{ClassParseError, NodeKind};
use mikui_wgpu::{sidebar::WgpuSidebar, WgpuApp, WgpuRendererRegistry};

struct Unsupported;
impl Component for Unsupported {}

struct OnDrop(Box<dyn Fn()>);

impl Drop for OnDrop {
    fn drop(&mut self) {
        (self.0)();
    }
}

fn failed_empty(button: Button) -> Empty {
    Empty::new("No files").media(button).content(Unsupported)
}

fn unvisited_card_button(button: Button) -> Empty {
    Empty::new("Outer").content(Card::new().child(Unsupported).child(button))
}

fn failed_card_child(button: Button) -> Empty {
    Empty::new("Outer").content(Card::new().child(failed_empty(button)))
}

#[test]
fn failed_empty_callbacks_can_read_the_retained_tree_on_drop() {
    let calls = Rc::new(Cell::new(0));
    let pressed = Rc::clone(&calls);
    let core =
        Mikui::new().child(Button::new("Keep").on_press(move || pressed.set(pressed.get() + 1)));
    let existing = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert!(app.focus_node(existing));
    let owner = app.core().unwrap();
    let registry = owner.borrow().registry().clone();
    let (root, action, handler) = {
        let core = owner.borrow();
        let tree = core.tree();
        let root = tree.root();
        let NodeKind::Button(button) = &tree.get(existing).unwrap().kind else {
            panic!("expected existing button");
        };
        let action = button.on_press.unwrap();
        (root, action, Rc::clone(tree.actions().get(action).unwrap()))
    };
    let dropped = Rc::new(Cell::new(0));
    let probe = || {
        let owner = Rc::clone(owner);
        let dropped = Rc::clone(&dropped);
        OnDrop(Box::new(move || {
            let core = owner.borrow();
            assert_eq!(core.children_len(), 1);
            assert_eq!(core.tree().actions().len(), 1);
            dropped.set(dropped.get() + 1);
        }))
    };

    let button = || {
        let capture = probe();
        Button::new("Browse").on_press(move || {
            let _keep = &capture;
        })
    };
    let content = probe();
    let cases = [
        Empty::new("Media").media(button()).content(Unsupported),
        Empty::new("Content")
            .content(Checkbox::new().on_change(move |_| {
                let _keep = &content;
            }))
            .content(Unsupported),
        Empty::new("Unvisited action")
            .content(Unsupported)
            .action(button()),
        Empty::new("Nested").content(Empty::new("Inner").media(button()).content(Unsupported)),
        unvisited_card_button(button()),
        failed_card_child(button()),
    ];
    for (index, mut empty) in cases.into_iter().enumerate() {
        let result = empty.lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry);
        assert!(matches!(result, Err(ClassParseError::UnknownToken(_))));
        assert_eq!(dropped.get(), index);
        assert_eq!(app.focused_node(), Some(existing));
        drop(empty);
        assert_eq!(dropped.get(), index + 1);
    }

    let core = owner.borrow();
    let actions = core.tree().actions();
    assert!(Rc::ptr_eq(&handler, actions.get(action).unwrap()));
    actions.fire(action);
    assert_eq!(calls.get(), 1);
}

fn check_retained_parent<C: LowerToTree>(wrap: impl FnOnce(Button) -> C) {
    let app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let owner = app.core().unwrap();
    let mut registry = owner.borrow().registry().clone();
    registry.register::<C>();
    let dropped = Rc::new(Cell::new(false));
    let capture = {
        let owner = Rc::clone(owner);
        let dropped = Rc::clone(&dropped);
        OnDrop(Box::new(move || {
            // The parent may have added its own nodes, but the failed
            // Empty must not leave the staged button in the live tree.
            assert!(!owner.borrow().tree().nodes().any(|node| {
                matches!(&node.kind, NodeKind::Button(button) if button.label == "Browse")
            }));
            dropped.set(true);
        }))
    };
    let mut parent = wrap(Button::new("Browse").on_press(move || {
        let _keep = &capture;
    }));
    {
        let mut core = owner.borrow_mut();
        let root = core.tree().root();
        let result = registry.lower(&mut parent, core.tree_mut(), root);
        assert!(matches!(result, Err(ClassParseError::UnknownToken(_))));
        assert!(!dropped.get());
    }
    drop(parent);
    assert!(dropped.get());
}

#[test]
fn view_keeps_the_failed_empty_alive_across_the_tree_borrow() {
    for build in [failed_empty, unvisited_card_button, failed_card_child] {
        check_retained_parent(|button| View::new().child(build(button)));
    }
}

#[test]
fn sidebar_keeps_the_failed_empty_alive_in_either_slot() {
    for build in [failed_empty, unvisited_card_button, failed_card_child] {
        check_retained_parent(|button| WgpuSidebar::new("Menu", build(button), View::new()));
        check_retained_parent(|button| WgpuSidebar::new("Menu", View::new(), build(button)));
    }
}

#[test]
fn composite_children_keep_failed_builders_and_unvisited_siblings_alive() {
    check_retained_parent(|button| {
        Empty::new("Scroll").content(ScrollArea::new().child(Unsupported).child(button))
    });
    check_retained_parent(|button| {
        Empty::new("Disclosure").content(Collapsible::new("Details").child(failed_empty(button)))
    });
    check_retained_parent(|button| {
        Empty::new("Accordion").content(
            Accordion::new()
                .item(AccordionItem::new("First").child(Unsupported))
                .item(AccordionItem::new("Later").child(button)),
        )
    });
    check_retained_parent(|button| {
        Empty::new("Tabs").content(Tabs::new().tab("First", Unsupported).tab("Later", button))
    });
    check_retained_parent(|button| {
        Empty::new("Table").content(
            Table::new().row(TableRow::new().cell(TableCell::new().child(failed_empty(button)))),
        )
    });
}
