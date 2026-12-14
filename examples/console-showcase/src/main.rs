mod data_table;
mod kbd;
mod navigation_menu;
mod resizable;
mod sidebar;
mod toast;

use mikui::{Button, Card, Text, TextVariant};
use showcase_common::create_showcase_ui_with_section;

fn previews() -> Card {
    // The grouped showcase already owns raw mode and cursor restoration.
    let launcher = |name: &'static str, preview: fn() -> std::io::Result<()>| {
        Button::new(name).on_press(move || {
            if let Err(error) = preview() {
                eprintln!("Could not display {name}: {error}");
            }
        })
    };
    Card::new()
        .class("p-6")
        .child(Text::new("Data display").variant(TextVariant::Heading2))
        .child(launcher("Data Table", data_table::preview))
        .child(launcher("Kbd", kbd::preview))
        .child(Text::new("Actions").variant(TextVariant::Heading2))
        .child(launcher("Toggle", || toggles(false)))
        .child(launcher("Toggle Group", || toggles(true)))
}

fn toggles(group: bool) -> std::io::Result<()> {
    use showcase_common::{toggles, CoreMikui};
    let (title, recipe) = if group {
        ("Toggle Group", toggles::group())
    } else {
        ("Toggle", toggles::toggle())
    };
    let core = CoreMikui::new()
        .child(Text::new(title).variant(TextVariant::Heading2))
        .child(recipe);
    if std::env::var_os("HEADLESS").is_some() {
        let mut layout = Vec::new();
        mikui_console::components::walk_tree_with_width(
            core.tree(),
            &mut layout,
            &mut Vec::new(),
            Default::default(),
            39,
        );
        return Ok(());
    }
    let nested = crossterm::terminal::is_raw_mode_enabled()?;
    let result = mikui_console::Mikui::from_core(core)?.run_retained();
    if nested {
        crossterm::execute!(std::io::stdout(), crossterm::cursor::Hide)?;
    }
    result
}

fn main() -> std::io::Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("--toggle") => return toggles(false),
        Some("--toggle-group") => return toggles(true),
        _ => {}
    }
    if std::env::args().nth(1).as_deref() == Some("--kbd") {
        return kbd::run();
    }
    if std::env::args().nth(1).as_deref() == Some("--data-table") {
        return data_table::run();
    }
    if std::env::args().any(|arg| arg == "--navigation-menu") {
        return navigation_menu::run();
    }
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
    mikui::run!(
        || create_showcase_ui_with_section(Some(previews())),
        console
    )
}
