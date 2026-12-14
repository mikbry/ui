use showcase_common::create_showcase_ui;

mod resizable;

fn main() -> std::io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--resizable") {
        return resizable::run().map_err(std::io::Error::other);
    }

    println!("mikui: Creating console app...");
    mikui::run!(create_showcase_ui, console)
}
