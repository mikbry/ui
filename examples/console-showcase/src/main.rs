mod navigation_menu;

use showcase_common::create_showcase_ui;

fn main() -> std::io::Result<()> {
    if std::env::args().any(|arg| arg == "--navigation-menu") {
        return navigation_menu::run();
    }
    println!("mikui: Creating console app...");
    mikui::run!(create_showcase_ui, console)
}
