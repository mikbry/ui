use showcase_common::create_showcase_ui;

fn main() -> std::io::Result<()> {
    println!("mikui: Creating console app...");
    mikui::run!(create_showcase_ui, console)
}
