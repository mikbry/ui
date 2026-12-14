use showcase_common::create_showcase_ui;

mod sidebar;

fn main() -> std::io::Result<()> {
    if std::env::args().any(|arg| arg == "--sidebar") {
        let right = std::env::args().any(|arg| arg == "--right");
        return sidebar::run(right);
    }
    println!("mikui: Creating console app...");
    mikui::run!(create_showcase_ui, console)
}
