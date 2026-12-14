mod navigation_menu;
mod resizable;
mod sidebar;

use showcase_common::create_showcase_ui;

fn main() -> std::io::Result<()> {
    if std::env::args().any(|arg| arg == "--navigation-menu") {
        return navigation_menu::run();
    }
    if std::env::args().nth(1).as_deref() == Some("--input-group") {
        // Retained output owns stdout until the session ends.
        let actions = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = actions.clone();
        mikui_console::Mikui::new()?
            .child(mikui::Text::new("Input Group"))
            .child(showcase_common::input_groups(move |name| {
                log.borrow_mut().push(name)
            }))
            .run_retained()?;
        for name in actions.borrow().iter() {
            println!("Input Group: {name}");
        }
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--resizable") {
        return resizable::run().map_err(std::io::Error::other);
    }

    if std::env::args().any(|arg| arg == "--sidebar") {
        let right = std::env::args().any(|arg| arg == "--right");
        return sidebar::run(right);
    }

    println!("mikui: Creating console app...");
    mikui::run!(create_showcase_ui, console)
}
