use showcase_common::create_showcase_ui;

mod resizable;
mod sidebar;
mod toast;

fn main() -> std::io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--toast") {
        return toast::run(std::env::args().any(|arg| arg == "--bottom-right"));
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
