//! A group of four views with a handler of a few lines, the second member
//! disabled, between two buttons.
#![allow(dead_code)]
use mikui_core::components::{
    view_input::{TabindexFocus, ViewEvent, ViewInput},
    Button, Mikui, Text, View,
};
use mikui_runtime::{view_geometry::ElementAttributes, AppTree, NodeId};
use std::cell::RefCell;

pub const NAMES: [&str; 4] = ["0", "1", "2", "3"];
pub const DISABLED: usize = 1;

/// Replace what the last test put in the page. The test runner writes there too.
pub fn attach(element: &web_sys::Element) {
    let document = mikui_web::document();
    if let Ok(Some(last)) = document.query_selector("#view-focus") {
        last.remove();
    }
    let holder = document.create_element("div").unwrap();
    holder.set_id("view-focus");
    holder.append_child(element).unwrap();
    document.body().unwrap().append_child(&holder).unwrap();
}

thread_local! {
    static HEARD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// What the view was told and did, since the last call.
pub fn heard() -> Vec<String> {
    HEARD.take()
}

fn attributes(member: usize, stop: bool) -> ElementAttributes {
    let mut list = vec![
        ("role", "tab".to_owned()),
        ("data-member", NAMES[member].to_owned()),
        ("tabindex", if stop { "0" } else { "-1" }.to_owned()),
    ];
    if member == DISABLED {
        list.push(("aria-disabled", "true".to_owned()));
    }
    ElementAttributes(list)
}

fn activated(member: usize) -> usize {
    HEARD.with_borrow_mut(|heard| heard.push(format!("activate {member}")));
    member
}

fn handle(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(mut input) = tree.binding::<ViewInput>(root).cloned() else {
        return false;
    };
    let members = input.interactive.clone();
    let at = |id| members.iter().position(|&member| member == id);
    let next = match event {
        ViewEvent::Key(id, key @ ("ArrowRight" | "ArrowLeft")) => {
            let step = if key == "ArrowRight" { 1 } else { -1 };
            let next = at(id).and_then(|i| i.checked_add_signed(step));
            next.filter(|&i| i < members.len())
        }
        // A key reaches a disabled member, and the view ignores it.
        ViewEvent::Key(id, "Enter" | " ") => at(id).filter(|&i| i != DISABLED).map(activated),
        // A host must send none for a disabled member of a group.
        ViewEvent::Activate(id) => at(id).map(activated),
        ViewEvent::Focus(id) => {
            let member = at(id);
            if let Some(member) = member {
                HEARD.with_borrow_mut(|heard| heard.push(format!("focus {member}")));
            }
            member
        }
        _ => None,
    };
    let Some(next) = next else {
        return false;
    };
    for (member, &id) in members.iter().enumerate() {
        tree.set_presentation(id, attributes(member, member == next));
    }
    input.set_focus(members[next]);
    tree.set_binding(root, input);
    true
}

/// The view, and its members. Without `marked` the group is an ordinary one.
pub fn view(marked: bool) -> (Mikui, Vec<NodeId>) {
    let mut group = View::new();
    for name in ["Zero", "One", "Two", "Three"] {
        group = group.child(View::new().child(Text::new(name)));
    }
    let mut app = Mikui::new()
        .child(Button::new("Before").on_press(|| {}))
        .child(group)
        .child(Button::new("After").on_press(|| {}));
    let tree = app.tree_mut();
    let root = tree.get(tree.root()).unwrap().children[1];
    let members = tree.get(root).unwrap().children.clone();
    for (member, &id) in members.iter().enumerate() {
        tree.set_presentation(id, attributes(member, member == 0));
    }
    tree.set_binding(root, ViewInput::group(root, members.clone(), handle));
    if marked {
        tree.set_presentation(root, TabindexFocus);
    }
    heard();
    (app, members)
}
