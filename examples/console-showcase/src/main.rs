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
        .child(launcher("Kbd", || passive::KBD.preview()))
        .child(launcher("Item", item::preview))
        .child(launcher("Hover Card", hover_card::preview))
        .child(launcher("Typography", typography::preview))
        .child(launcher("Avatar", || passive::AVATAR.preview()))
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

#[allow(deprecated)] // the showcase still runs on `Mikui` and `run!`
fn main() -> std::io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    for arg in &args {
        match arg.as_str() {
            "--chart" => {
                let preview = mikui::ScrollArea::new().child(showcase_common::chart::console());
                return mikui::Mikui::new()
                    .and_then(|app| app.child(preview).run())
                    .map_err(std::io::Error::other);
            }
            "--combobox" => return combobox::run(&args),
            "--context-menu" => {
                let core = showcase_common::CoreMikui::new()
                    .child(showcase_common::context_menu::recipe());
                return mikui_console::Mikui::from_core(core)?.run();
            }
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
            "--field" => {
                return mikui::Mikui::new()
                    .and_then(|app| {
                        app.child(mikui::ScrollArea::new().child(showcase_common::field_example()))
                            .run()
                    })
                    .map_err(std::io::Error::other);
            }
            "--avatar" => return passive::AVATAR.run(),
            "--kbd" => return passive::KBD.run(),
            "--native-select" => {
                return mikui_console::Mikui::new()?
                    .child(Text::new("Native Select").variant(TextVariant::Heading2))
                    .child(showcase_common::native_select_examples())
                    .run_retained();
            }
            "--navigation-menu" => return navigation_menu::run(),
            "--popover" => {
                return mikui_console::Mikui::new()?
                    .child(showcase_common::popover_section())
                    .run_retained()
            }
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
            "--toggle" => return toggles(false),
            "--toggle-group" => return toggles(true),
            _ => {}
        }
    }

    println!("mikui: Creating console app...");
    mikui::run!(
        || create_showcase_ui_with_section(Some(previews())),
        console
    )
}
