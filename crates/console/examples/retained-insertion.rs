//! Live insertion through `Mikui::from_core(core)?.run_retained()`.
//! Enter on "Mutate keyed rows" inserts before it, then removes/reorders,
//! then removes the inserted control. Repeat to exercise recycled slots.
use mikui_console::Mikui;
use mikui_core::components::{Button, Text, TextField};
use mikui_runtime::{diff_keyed, ButtonVariant, DiffOp, TextVariant};
use std::{cell::Cell, collections::HashMap, rc::Rc};

fn main() -> std::io::Result<()> {
    let survivor_calls = Rc::new(Cell::new(0));
    let callback = survivor_calls.clone();
    let inserted_calls = Rc::new(Cell::new(0));
    let mut core = mikui_core::components::Mikui::new()
        .child(Text::new("Stationary prefix"))
        .child(TextField::new("aé界"))
        .child(Button::new("Surviving action").on_press(move || callback.set(callback.get() + 1)));
    let tree = core.tree_mut();
    let root = tree.root();
    let ids = tree.get(root).unwrap().children.clone();
    let action = tree.actions_mut().register_remote();
    let button = tree
        .push_button(
            root,
            "Mutate keyed rows",
            ButtonVariant::Primary,
            "",
            Some(action),
        )
        .unwrap();
    assert!(tree.reorder_children(root, &[ids[0], button, ids[1], ids[2]]));
    let mut keyed = vec![
        ("prefix", ids[0]),
        ("mutate", button),
        ("field", ids[1]),
        ("survivor", ids[2]),
    ];
    let mutations = Rc::new(Cell::new(0));
    let counter = mutations.clone();
    let calls = inserted_calls.clone();
    tree.actions_mut().set_remote_hook(move |tree, fired| {
        assert_eq!(fired, action);
        let new: &[&str] = match counter.get() % 3 {
            0 => &["prefix", "text", "inserted", "mutate", "field", "survivor"],
            1 => &["prefix", "mutate", "field", "inserted", "survivor"],
            _ => &["prefix", "mutate", "field", "survivor"],
        };
        let mut nodes: HashMap<_, _> = keyed.iter().copied().collect();
        for op in diff_keyed(&keyed, new, |_, _| false) {
            match op {
                DiffOp::Remove { key, node } => {
                    tree.remove_node(node).unwrap();
                    assert!(tree.get(node).is_none());
                    nodes.remove(key);
                }
                DiffOp::Insert { key, .. } => {
                    let node = if key == "text" {
                        tree.push_text(root, "Inserted text", TextVariant::Body, "")
                            .unwrap()
                    } else {
                        assert_eq!(key, "inserted");
                        let callback = calls.clone();
                        let action = tree
                            .actions_mut()
                            .register_local(move |_| callback.set(callback.get() + 1));
                        tree.push_button(
                            root,
                            "Inserted action",
                            ButtonVariant::Primary,
                            "",
                            Some(action),
                        )
                        .unwrap()
                    };
                    nodes.insert(key, node);
                }
                DiffOp::Move { .. } => {}
                DiffOp::Update { .. } => unreachable!("unchanged surviving props"),
            }
        }
        keyed = new.iter().map(|key| (*key, nodes[key])).collect();
        let order: Vec<_> = keyed.iter().map(|(_, id)| *id).collect();
        tree.reorder_children(root, &order);
        assert_eq!(tree.get(root).unwrap().children, order);
        counter.set(counter.get() + 1);
    });
    let app = Mikui::from_core(core)?;
    if std::env::args().any(|arg| arg == "--fresh") {
        app.run()?;
    } else {
        app.run_retained()?;
    }
    println!(
        "mutations={} inserted_calls={} survivor_calls={}",
        mutations.get(),
        inserted_calls.get(),
        survivor_calls.get()
    );
    Ok(())
}
