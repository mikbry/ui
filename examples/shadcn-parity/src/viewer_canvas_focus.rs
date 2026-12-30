//! The page of `verify-canvas-focus.mjs`: controls far enough apart that a
//! window shows only some of them. Not in the viewer's catalogue.
use mikui_core::components::{
    Button, Select, SelectOption, Slider, TextField, ToggleGroup, ToggleGroupItem, View,
};
use mikui_runtime::TextFieldKind;

fn gap() -> View {
    View::new().class("h-96")
}

pub(super) fn examples() -> View {
    let fruit = ["Apple", "Banana", "Blueberry", "Grapes", "Pineapple"]
        .into_iter()
        .map(|name| SelectOption::new(name, name));
    View::new()
        .class("flex flex-col items-start p-6")
        .child(Button::new("first").on_press(|| {}))
        .child(gap())
        .child(
            TextField::new("")
                .placeholder("name")
                .accessible_name("name")
                .class("w-64"),
        )
        .child(gap())
        .child(Button::new("link").link("#elsewhere"))
        .child(gap())
        .child(Slider::new().max(100.0).values([50.0]).class("w-64"))
        .child(gap())
        .child(
            Select::new()
                .aria_label("fruit")
                .group("Fruits", fruit)
                .class("w-48"),
        )
        .child(gap())
        .child(
            ToggleGroup::single("style")
                // Far apart, so that an arrow moves the focus out of view.
                .class("flex-col gap-96")
                .item(ToggleGroupItem::new("bold"))
                .item(ToggleGroupItem::new("italic")),
        )
        .child(gap())
        .child(
            TextField::new("")
                .placeholder("picture")
                .accessible_name("picture")
                .kind(TextFieldKind::File)
                .class("w-64"),
        )
        .child(gap())
        .child(Button::new("last").on_press(|| {}))
}
