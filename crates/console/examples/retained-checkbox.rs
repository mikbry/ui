//! Ordinary AppTree Checkbox state through the normal retained Console loop.
use mikui_console::Mikui;
use mikui_core::components::{Button, Checkbox, Text, TextField};
use mikui_runtime::{ButtonVariant, NodeKind};
use std::{cell::RefCell, rc::Rc};

fn main() -> std::io::Result<()> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let callback = seen.clone();
    let mut core = mikui_core::components::Mikui::new()
        .child(Text::new("Stationary prefix"))
        .child(Button::new("Change checkbox props"))
        .child(
            Checkbox::new()
                .indeterminate(true)
                .on_change(move |v| callback.borrow_mut().push(v)),
        )
        .child(Checkbox::new().checked(true))
        .child(TextField::new("aé界"))
        .child(Text::new("Stationary suffix"));
    let tree = core.tree_mut();
    let root = tree.root();
    let ids = tree.get(root).unwrap().children.clone();
    let action = tree.actions_mut().register_remote();
    tree.set_button_props(
        ids[1],
        "Change checkbox props",
        ButtonVariant::Primary,
        Some(action),
    );
    let mutations = Rc::new(std::cell::Cell::new(0));
    let counter = mutations.clone();
    tree.actions_mut().set_remote_hook(move |tree, fired| {
        assert_eq!(fired, action);
        let NodeKind::Custom { props, .. } = &tree.get(ids[2]).unwrap().kind else {
            unreachable!();
        };
        let mut next = props.clone();
        let disabled = counter.get() % 2 == 0;
        next["disabled"] = disabled.into();
        next["checked"] = (!disabled).into();
        next["indeterminate"] = (!disabled).into();
        tree.set_custom_props(ids[2], &next);
        counter.set(counter.get() + 1);
    });
    let app = Mikui::from_core(core)?;
    if std::env::args().any(|arg| arg == "--fresh") {
        app.run()?;
    } else {
        app.run_retained()?;
    }
    println!("mutations={} changes={:?}", mutations.get(), seen.borrow());
    Ok(())
}
