//! `cargo run --locked -p mikui-console --example retained-keyed`
//! Enter moves the selected button with its stable key. Right adjusts a
//! picker; Up/Down navigates. The existing remote-action hook supplies the
//! live tree mutation, as it does for bindings handing a tree to Console.
use mikui_console::Mikui;
use mikui_core::components::{RadioGroup, SegmentedSelect, Select, Text};
use mikui_runtime::ButtonVariant;
use std::{cell::Cell, rc::Rc};

fn main() -> std::io::Result<()> {
    let changes = Rc::new(Cell::new(0));
    let a = changes.clone();
    let b = changes.clone();
    let c = changes.clone();
    let mut core = mikui_core::components::Mikui::new()
        .child(
            Select::new()
                .option("Select A")
                .option("Select B")
                .selected(0)
                .on_change(move |_| a.set(a.get() + 1)),
        )
        .child(
            RadioGroup::new()
                .option("Radio A")
                .option("Radio B")
                .selected(0)
                .on_change(move |_| b.set(b.get() + 1)),
        )
        .child(
            SegmentedSelect::new()
                .option("Segment A")
                .option("Segment B")
                .on_change(move |_| c.set(c.get() + 1)),
        )
        .child(Text::new("Stationary sibling"));
    let tree = core.tree_mut();
    let root = tree.root();
    let children = tree.get(root).unwrap().children.clone();
    let action = tree.actions_mut().register_remote();
    let button = tree
        .push_button(
            root,
            "Move stable key",
            ButtonVariant::Primary,
            "",
            Some(action),
        )
        .unwrap();
    let initial = [button, children[0], children[1], children[2], children[3]];
    let moved = [children[0], children[1], button, children[2], children[3]];
    tree.reorder_children(root, &initial);
    let button_node = tree.get(button).unwrap().clone();
    let registrations = tree.actions().len();
    let moves = Rc::new(Cell::new(0));
    let counter = moves.clone();
    tree.actions_mut().set_remote_hook(move |tree, fired| {
        assert_eq!(fired, action);
        let order = if counter.get() % 2 == 0 {
            &moved
        } else {
            &initial
        };
        assert!(tree.reorder_children(root, order));
        assert_eq!(tree.actions().len(), registrations);
        // The moved button and its action keep their identities. Picker
        // prop changes made later are allowed; registrations stay live.
        assert_eq!(tree.get(button).unwrap(), &button_node);
        assert!(tree.actions().contains(action));
        counter.set(counter.get() + 1);
    });
    let app = Mikui::from_core(core)?;
    if std::env::args().any(|arg| arg == "--fresh") {
        app.run()?;
    } else {
        app.run_retained()?;
    }
    println!("moves={} picker_changes={}", moves.get(), changes.get());
    Ok(())
}
