use std::{cell::RefCell, io, rc::Rc};

use mikui_console::prelude::{Mikui, Text};

pub(super) fn run() -> io::Result<()> {
    // Retained output owns stdout until the session ends.
    let actions = Rc::new(RefCell::new(Vec::new()));
    let log = actions.clone();
    Mikui::new()?
        .child(Text::new("Input Group"))
        .child(showcase_common::input_groups(move |name| {
            log.borrow_mut().push(name)
        }))
        .run_retained()?;
    for name in actions.borrow().iter() {
        println!("Input Group: {name}");
    }
    Ok(())
}
