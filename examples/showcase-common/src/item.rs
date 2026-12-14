//! One grouped Item recipe shared by the browser, terminal and native catalogue.

pub use mikui_core::components::Mikui as CoreMikui;
use mikui_core::components::{Button, Item, ItemGroup, ItemMedia, ItemSize, ItemVariant};
use mikui_core::headless::ButtonVariant;
use std::{cell::Cell, rc::Rc};

pub const READY: &str = "No actions yet";

pub fn items(report: impl Fn(String) + 'static) -> ItemGroup {
    let report = Rc::new(report);
    let count = Rc::new(Cell::new(0_u32));
    let action = |label: &'static str| {
        let report = report.clone();
        let count = count.clone();
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .on_press(move || {
                count.set(count.get() + 1);
                report(format!("{label} ({})", count.get()));
            })
    };
    ItemGroup::new()
        .item(
            Item::new("Project files")
                .variant(ItemVariant::Outline)
                .media(ItemMedia::Icon("F".into()))
                .description("Three files ready for review.")
                .action(action("Open"))
                .action(action("Share").disabled(true)),
        )
        .item(
            Item::new("Offline copy")
                .variant(ItemVariant::Muted)
                .size(ItemSize::Sm)
                .description("Saved on this device."),
        )
        .item(
            Item::new("Activity")
                .media(ItemMedia::Text("24h".into()))
                .description("Changes since yesterday.")
                .action(action("Refresh")),
        )
}
