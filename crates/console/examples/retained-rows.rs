//! Live keyed removal through the ordinary Console action and retained loop.
//! Enter twice removes neighboring rows, then the selected button itself.
use mikui_console::Mikui;
use mikui_core::components::{Button, Text, TextField};
use mikui_runtime::ButtonVariant;
use std::{cell::Cell, rc::Rc};

fn main() -> std::io::Result<()> {
    let calls = Rc::new(Cell::new(0));
    let callback = calls.clone();
    let mut core = mikui_core::components::Mikui::new()
        .child(Text::new("Stationary prefix"))
        .child(Button::new("Removed control").on_press(|| panic!("retired action")))
        .child(Text::new("Removed text"))
        .child(TextField::new("aé界"))
        .child(Button::new("Surviving action").on_press(move || callback.set(callback.get() + 1)));
    let tree = core.tree_mut();
    let root = tree.root();
    let ids = tree.get(root).unwrap().children.clone();
    let action = tree.actions_mut().register_remote();
    let button = tree
        .push_button(
            root,
            "Remove keyed rows",
            ButtonVariant::Primary,
            "",
            Some(action),
        )
        .unwrap();
    assert!(tree.reorder_children(root, &[ids[0], button, ids[1], ids[2], ids[3], ids[4]]));
    let removals = Rc::new(Cell::new(0));
    let counter = removals.clone();
    tree.actions_mut().set_remote_hook(move |tree, fired| {
        assert_eq!(fired, action);
        if counter.get() == 0 {
            tree.remove_node(ids[1]).unwrap();
            tree.remove_node(ids[2]).unwrap();
            assert!(tree.remove_node(ids[1]).is_none());
            assert!(!tree.set_text(ids[2], "stale"));
        } else {
            tree.remove_node(button).unwrap();
        }
        counter.set(counter.get() + 1);
    });
    let app = Mikui::from_core(core)?;
    if std::env::args().any(|arg| arg == "--fresh") {
        app.run()?;
    } else {
        app.run_retained()?;
    }
    println!("removals={} survivor_calls={}", removals.get(), calls.get());
    Ok(())
}
