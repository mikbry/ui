use super::{children, frame, press, send0, send1, text, Bool, Cell, Id, Retained};
use mikui_core::components::{Menubar, MenubarMenu};
use std::rc::Rc;

const EXPORT: &str = "Export the current document with all annotations and comments";

pub(super) fn commands(count: Rc<Cell<u32>>) -> Menubar {
    Menubar::new("Commands")
        .menu(MenubarMenu::new("File").item("New"))
        .menu(MenubarMenu::new("Shared").disabled(true))
        .menu(
            MenubarMenu::new("Export")
                .item("Preview")
                .item_disabled("Unavailable")
                .item(EXPORT),
        )
        .on_select(move |selection| {
            assert_eq!((selection.menu, selection.item), (2, 2));
            count.set(count.get() + 1);
        })
}

pub(super) fn find(view: Id, role: &str, name: &str) -> Retained {
    let mut stack = unsafe { children(view) };
    while let Some(node) = stack.pop() {
        unsafe {
            if text(node, c"accessibilityRole") == role && text(node, c"accessibilityLabel") == name
            {
                return Retained::new(node);
            }
            stack.extend(children(node));
        }
    }
    panic!("missing {role} {name}");
}

pub(super) fn exercise(view: Id, count: &Cell<u32>, redraw: &mut impl FnMut()) -> Retained {
    let bar = find(view, "AXMenuBar", "Commands");
    let export = find(bar.0, "AXMenuBarItem", "Export");
    let shared = find(bar.0, "AXMenuBarItem", "Shared");
    let focused =
        |node| unsafe { send0::<Bool>(node, c"isAccessibilityFocused") != Bool::from(false) };
    let focus =
        |node| unsafe { send1::<_, ()>(node, c"setAccessibilityFocused:", Bool::from(true)) };
    let expanded =
        || unsafe { send0::<Bool>(export.0, c"isAccessibilityExpanded") != Bool::from(false) };
    let disabled = |node| {
        assert_eq!(
            unsafe { send0::<Bool>(node, c"isAccessibilityEnabled") },
            Bool::from(false)
        );
        assert!(!press(node));
        focus(node);
    };
    assert!(!expanded());
    disabled(shared.0);
    focus(export.0);
    redraw();
    assert!(focused(export.0) && !expanded());
    assert!(press(export.0));
    redraw();
    assert!(expanded());
    let popup = find(view, "AXMenu", "Export");
    let preview = find(popup.0, "AXMenuItem", "Preview");
    let unavailable = find(popup.0, "AXMenuItem", "Unavailable");
    let command = find(popup.0, "AXMenuItem", EXPORT);
    assert!(focused(preview.0) && !focused(export.0));
    unsafe {
        assert_eq!(send0::<Id>(command.0, c"accessibilityParent"), popup.0);
        let panel = frame(children(view)[0]);
        let row = frame(command.0);
        assert!(row.height > 0.0 && row.x + row.width > panel.x + panel.width);
    }
    disabled(unavailable.0);
    focus(command.0);
    redraw();
    assert!(focused(command.0) && !focused(preview.0));
    assert_eq!(count.get(), 0);
    assert!(press(command.0));
    assert!(!press(command.0));
    redraw();
    assert_eq!(count.get(), 1);
    assert!(focused(export.0) && !expanded());
    command.assert_detached();
    popup.assert_detached();
    assert!(press(export.0));
    redraw();
    let reopened = find(view, "AXMenuItem", EXPORT);
    assert_ne!(command.0, reopened.0);
    command.assert_detached();
    assert!(press(export.0));
    redraw();
    reopened.assert_detached();
    assert_eq!(count.get(), 1);
    println!("AppKit Menubar passed focus, expansion, off-drawer Press, disabled and stale checks");
    export
}
