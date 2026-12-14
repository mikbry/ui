mod combobox;
mod data_table;
mod navigation_menu;
mod resizable;
mod sidebar;
mod toast;

use showcase_common::create_showcase_ui_with_section;

fn main() -> std::io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    for arg in &args {
        match arg.as_str() {
            "--combobox" => return combobox::run(&args),
            "--data-table" => return data_table::run(),
            "--navigation-menu" => return navigation_menu::run(),
            "--resizable" => return resizable::run().map_err(std::io::Error::other),
            "--sidebar" => return sidebar::run(args.iter().any(|arg| arg == "--right")),
            "--toast" => return toast::run(args.iter().any(|arg| arg == "--bottom-right")),
            _ => {}
        }
    }

    println!("mikui: Creating console app...");
    mikui::run!(
        || create_showcase_ui_with_section(Some(data_table::section())),
        console
    )
}
