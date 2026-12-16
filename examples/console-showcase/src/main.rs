mod combobox;
mod data_table;
mod hover_card;
mod input_group;
mod item;
mod navigation_menu;
mod passive;
mod resizable;
mod sidebar;
mod toast;
mod typography;

use mikui::{Button, Card, Text, TextVariant};
use showcase_common::create_showcase_ui_with_section;

fn data_display() -> Card {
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
        .child(launcher("Kbd", || passive::KBD.preview()))
        .child(launcher("Item", item::preview))
        .child(launcher("Hover Card", hover_card::preview))
        .child(launcher("Typography", typography::preview))
        .child(launcher("Avatar", || passive::AVATAR.preview()))
}

fn main() -> std::io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    for arg in &args {
        match arg.as_str() {
            "--combobox" => return combobox::run(&args),
            "--conversation" => {
                return mikui_console::Mikui::new()?
                    .child(
                        mikui::ScrollArea::new()
                            .class("flex-1")
                            .child(showcase_common::conversation()),
                    )
                    .run();
            }
            "--data-table" => return data_table::run(),
            "--direction" => {
                return mikui::run!(
                    || mikui::Mikui::new()
                        .map(|app| app.child(showcase_common::direction_section())),
                    console
                );
            }
            "--hover-card" => return hover_card::run(),
            "--input-group" => return input_group::run(),
            "--item" => return item::run(),
            "--avatar" => return passive::AVATAR.run(),
            "--kbd" => return passive::KBD.run(),
            "--native-select" => {
                return mikui_console::Mikui::new()?
                    .child(Text::new("Native Select").variant(TextVariant::Heading2))
                    .child(showcase_common::native_select_examples())
                    .run_retained();
            }
            "--navigation-menu" => return navigation_menu::run(),
            "--resizable" => return resizable::run().map_err(std::io::Error::other),
            "--sidebar" => return sidebar::run(args.iter().any(|arg| arg == "--right")),
            "--slider" => {
                return mikui_console::Mikui::new()?
                    .child(Text::new("Slider"))
                    .child(showcase_common::slider::recipe())
                    .run_retained();
            }
            "--spinner" => {
                let preview = mikui::ScrollArea::new().child(showcase_common::spinner_preview());
                return mikui::Mikui::new()
                    .and_then(|app| app.child(preview).run_retained())
                    .map_err(std::io::Error::other);
            }
            "--toast" => return toast::run(args.iter().any(|arg| arg == "--bottom-right")),
            "--typography" => return typography::run(),
            _ => {}
        }
    }

    println!("mikui: Creating console app...");
    mikui::run!(
        || create_showcase_ui_with_section(Some(data_display())),
        console
    )
}
