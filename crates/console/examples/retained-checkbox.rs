//! Ordinary AppTree Checkbox state through the normal retained Console loop.
use mikui_console::Mikui;
use mikui_core::components::{Button, Checkbox, Text, TextField, View};
use mikui_runtime::{ButtonVariant, NodeKind};
use std::{cell::RefCell, rc::Rc};

fn main() -> std::io::Result<()> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let callback = seen.clone();
    let nested = std::env::args().any(|arg| arg == "--nested");
    let trigger = Button::new("Change checkbox props");
    let checkbox = Checkbox::new()
        .indeterminate(true)
        .on_change(move |v| callback.borrow_mut().push(v));
    let sibling = Checkbox::new().default_checked(true);
    let field = TextField::new("aé界");
    let mut core = mikui_core::components::Mikui::new().child(Text::new("Stationary prefix"));
    core = if nested {
        core.child(
            View::new()
                .child(trigger)
                .child(View::new().child(checkbox).child(sibling))
                .child(field),
        )
    } else {
        core.child(trigger)
            .child(checkbox)
            .child(sibling)
            .child(field)
    };
    core = core.child(Text::new("Stationary suffix"));
    let tree = core.tree_mut();
    let root = tree.root();
    let ids = &tree.get(root).unwrap().children;
    let (trigger, checkbox) = if nested {
        let group = &tree.get(ids[1]).unwrap().children;
        (group[0], tree.get(group[1]).unwrap().children[0])
    } else {
        (ids[1], ids[2])
    };
    let action = tree.actions_mut().register_remote();
    tree.set_button_props(
        trigger,
        "Change checkbox props",
        ButtonVariant::Primary,
        Some(action),
    );
    let mutations = Rc::new(std::cell::Cell::new(0));
    let counter = mutations.clone();
    tree.actions_mut().set_remote_hook(move |tree, fired| {
        assert_eq!(fired, action);
        let NodeKind::Custom { props, .. } = &tree.get(checkbox).unwrap().kind else {
            unreachable!();
        };
        let mut next = props.clone();
        let disabled = counter.get() % 2 == 0;
        next["disabled"] = disabled.into();
        next["checked"] = (!disabled).into();
        next["indeterminate"] = (!disabled).into();
        tree.set_custom_props(checkbox, &next);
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
