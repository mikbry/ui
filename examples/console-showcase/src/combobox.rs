//! Focused retained example in the grouped Console Showcase.

use mikui_console::{
    prelude::{ComboboxComponent, Menubar, MenubarMenu, Mikui, Text, View},
    toast::{ToastVariant, ToastViewport},
};
use std::time::{Duration, Instant};
use std::{cell::RefCell, io, rc::Rc};

pub(super) fn run(args: &[String]) -> io::Result<()> {
    let selections = Rc::new(RefCell::new(Vec::new()));
    let output = selections.clone();
    let app = Mikui::new()?
        .child(Text::new("Combobox - press Enter or click to search"))
        .child(
            View::new()
                .child(
                    ComboboxComponent::new("Framework")
                        .placeholder("Search frameworks")
                        .empty_message("No matching frameworks")
                        .item("Leptos")
                        .item_disabled("Dioxus")
                        .item("Yew")
                        .item("Sycamore")
                        .item("Svelte")
                        .item("Solid")
                        .item("Vue")
                        .on_select(move |i| output.borrow_mut().push(i)),
                )
                .child(
                    ComboboxComponent::new("Locked")
                        .item("Leptos")
                        .value(0)
                        .disabled(true),
                )
                .child(ComboboxComponent::new("Empty").placeholder("Search options")),
        );
    // The menu sits under the results. Its command arms a real deadline
    // without adding a timer or an input loop to the example.
    let app = if args.iter().any(|arg| arg == "--overlays") {
        let stack = app.toasts();
        app.child(
            Menubar::new("Commands")
                .menu(MenubarMenu::new("File").item("Notify"))
                .on_select(move |_| {
                    stack.borrow_mut().push(
                        ToastVariant::Info,
                        "Temporary",
                        Some(Instant::now() + Duration::from_secs(2)),
                    );
                }),
        )
        .child(showcase_common::dimensions_popover())
        .child(ToastViewport::default())
    } else {
        app
    };
    if args.iter().any(|arg| arg == "--fresh") {
        app.run()?;
    } else {
        app.run_retained()?;
    }
    // Only write outside the retained session, after terminal restoration.
    println!("Selected indices: {:?}", selections.borrow());
    Ok(())
}
