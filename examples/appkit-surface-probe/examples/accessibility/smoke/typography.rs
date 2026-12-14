//! Read the catalogue recipe through the actual AppKit child arrays.
use super::{
    children, frame, press, sel_registerName, send0, send1, text, Bool, Id, Retained, Surface,
};
use mikui_core::components::LowerToTree;
use mikui_wgpu::app::AppKitAccessibility;

const NAMES: [&str; 22] = [
    "Taxing Laughter: The Joke Tax Chronicles",
    "The People of the Kingdom",
    "The Joke Tax",
    "People stopped telling jokes",
    "The king, seeing how much happier his subjects were, realized the error of his ways and repealed the joke tax.",
    r#""After all," he said, "everyone enjoys a good joke, so it's only fair that they should pay for the privilege.""#,
    "King's Treasury", "People's happiness",
    "Empty", "Overflowing", "Modest", "Satisfied", "Full", "Ecstatic",
    "- 1st level of puns: 5 gold coins",
    "- 2nd level of jokes: 10 gold coins",
    "- 3rd level of one-liners : 20 gold coins",
    "@radix-ui/react-alert-dialog",
    "A modal dialog that interrupts the user with important content and expects a response.",
    "Are you absolutely sure?",
    "Email address",
    "Enter your email address.",
];

pub(super) fn exercise(view: Id, owner: &mut AppKitAccessibility<'_>, surface: &mut Surface<'_>) {
    let mut route = None;
    let result = owner.update(
        |app| {
            let mut core = app.core().unwrap().borrow_mut();
            let registry = core.registry().clone();
            let tree = core.tree_mut();
            let group = tree.push_view(tree.root(), "h-64").unwrap();
            let scroll = tree.push_scroll_area(group, "h-64").unwrap();
            let content = tree.push_view(scroll, "flex flex-col p-8").unwrap();
            showcase_common::typography::preview()
                .lower_to_tree(tree, content, &registry)
                .unwrap();
            route = Some((group, scroll));
        },
        |app| surface.present(app),
    );
    assert!(result.presented && result.published);
    let (group, scroll) = route.unwrap();
    let preview = unsafe { Retained::new(children(view)[1]) };
    let viewport = unsafe { frame(preview.0) };
    let mut read = 0;
    let mut retained = Vec::new();
    // Adjacent viewports overlap. Each must contain a contiguous slice of
    // the document, and the same visible leaf must keep its native object.
    for _ in 0..20 {
        let mut previous = None;
        for leaf in unsafe { children(preview.0) } {
            unsafe {
                assert_eq!(send0::<Id>(leaf, c"accessibilityParent"), preview.0);
                let bounds = frame(leaf);
                assert!(bounds.height > 0.0 && bounds.y >= viewport.y);
                assert!(bounds.y + bounds.height <= viewport.y + viewport.height);
                assert!(!press(leaf));
                assert_eq!(
                    send1::<_, Bool>(
                        leaf,
                        c"isAccessibilitySelectorAllowed:",
                        sel_registerName(c"setAccessibilityFocused:".as_ptr())
                    ),
                    Bool::from(false)
                );
                let role = text(leaf, c"accessibilityRole");
                let name = match role.as_str() {
                    "AXHeading" => text(leaf, c"accessibilityLabel"),
                    "AXStaticText" => text(leaf, c"accessibilityValue"),
                    _ => panic!("unexpected role {role}"),
                };
                let index = NAMES
                    .iter()
                    .position(|&n| n == name)
                    .unwrap_or_else(|| panic!("unexpected text {name}"));
                assert_eq!(role == "AXHeading", index < 4);
                if index < 4 {
                    let level: Id = send0(leaf, c"accessibilityValue");
                    assert_eq!(send0::<i32>(level, c"intValue"), index as i32 + 1);
                }
                if let Some(last) = previous {
                    assert_eq!(index, last + 1);
                }
                previous = Some(index);
                assert!(index <= read, "missing {}", NAMES[read]);
                if index == read {
                    retained.push(Retained::new(leaf));
                    read += 1;
                } else {
                    assert_eq!(retained[index].0, leaf);
                }
            }
        }
        if read == NAMES.len() {
            break;
        }
        let result = owner.update(
            |app| assert!(app.scroll_area_by(scroll, 120.0)),
            |app| surface.present(app),
        );
        assert!(result.presented && result.published);
    }
    assert_eq!(read, NAMES.len());
    retained[0].assert_detached();
    let result = owner.update(
        |app| {
            app.core()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .remove_node(group)
                .unwrap();
        },
        |app| surface.present(app),
    );
    assert!(result.presented && result.published);
    assert_eq!(unsafe { children(view) }.len(), 1);
    preview.assert_detached();
    for leaf in retained {
        leaf.assert_detached();
        for selector in [c"accessibilityLabel", c"accessibilityValue"] {
            assert!(unsafe { send0::<Id>(leaf.0, selector) }.is_null());
        }
    }
    println!("AppKit Typography passed all 22 names, heading levels, reading order and removal");
}
