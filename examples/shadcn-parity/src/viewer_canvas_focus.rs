//! The page of `verify-canvas-focus.mjs`: controls far enough apart that a
//! window shows only some of them, or what `?content=` names. Not in the
//! viewer's catalogue.
use mikui_core::components::combobox::Combobox;
use mikui_core::components::dropdown_menu::{DropdownMenu, MenuEntry};
use mikui_core::components::hover_card::HoverCard;
use mikui_core::components::navigation_menu::{
    NavigationMenu, NavigationMenuGroup, NavigationMenuLink,
};
use mikui_core::components::popover::Popover;
use mikui_core::components::{
    AlertDialog, Button, Calendar, ScrollArea, Select, SelectOption, Slider, TextField, Textarea,
    ToggleGroup, ToggleGroupItem, View,
};
use mikui_core::headless::CalendarDate;
use mikui_runtime::TextFieldKind;

fn gap() -> View {
    View::new().class("h-96")
}

fn button(name: &str) -> Button {
    Button::new(name).on_press(|| {})
}

fn field(name: &str) -> TextField {
    TextField::new("")
        .placeholder(name)
        .accessible_name(name)
        .class("w-64")
}

fn fruit() -> Select {
    let options = ["Apple", "Banana", "Blueberry", "Grapes", "Pineapple"]
        .into_iter()
        .map(|name| SelectOption::new(name, name));
    Select::new()
        .aria_label("fruit")
        .group("Fruits", options)
        .class("w-48")
}

/// Room for a ring around what is in it.
fn column() -> View {
    View::new().class("flex flex-col items-start gap-6 p-2")
}

/// Scroll areas: down, and across.
fn areas() -> View {
    let down = column()
        .child(fruit())
        .child(button("one"))
        .child(button("two"))
        .child(field("three"))
        .child(button("four"));
    let across = View::new()
        .class("flex gap-48 p-2 w-[800px]")
        .child(button("west"))
        .child(button("middle"))
        .child(button("east"))
        // The row's own padding is not scrolled into, as in a browser.
        .child(View::new().class("w-8 h-4"));
    View::new()
        .class("flex flex-col items-start p-6 gap-6")
        .child(ScrollArea::new().class("h-24 w-80").child(down))
        .child(
            ScrollArea::new()
                .class("h-24 w-64")
                .horizontal_scrollbar()
                .child(across),
        )
}

/// Editors taller than the window, or than their scroll area.
fn editors() -> View {
    let deep = column()
        .child(button("in"))
        .child(gap())
        .child(field("deep"));
    View::new()
        .class("flex flex-col items-start p-6 gap-6")
        .child(field("single"))
        .child(ScrollArea::new().class("h-40 w-96").child(deep))
        .child(
            ScrollArea::new()
                .class("h-40 w-96")
                .child(column().child(Textarea::new("").accessible_name("inner").rows(30))),
        )
        .child(Textarea::new("").accessible_name("notes").rows(60))
        .child(button("end"))
}

/// A modal dialog over a scroll area and a page that can scroll.
fn dialog() -> View {
    View::new()
        .class("flex flex-col items-start p-6 gap-6")
        .child(AlertDialog::new("ask").title("Sure?"))
        .child(
            ScrollArea::new().class("h-24 w-80").child(
                column()
                    .child(button("one"))
                    .child(button("two"))
                    .child(button("three")),
            ),
        )
        .child(gap())
        .child(button("end"))
}

/// Controls at the two ends of a canvas that fills a tall frame.
fn ends() -> View {
    View::new()
        .class("flex flex-col items-start p-6")
        .child(button("top"))
        .child(gap())
        .child(gap())
        .child(gap())
        .child(gap())
        .child(button("bottom"))
}

fn calendar() -> View {
    let day = CalendarDate::new(2026, 1, 14).expect("a date");
    View::new()
        .class("flex flex-col items-start p-6")
        .child(Calendar::new(day).cell_size(96))
}

/// A trigger between two gaps, for what opens a panel.
fn around(panel: impl mikui_core::components::Component + 'static) -> View {
    View::new()
        .class("flex flex-col items-start p-6")
        .child(gap())
        .child(panel)
        .child(gap())
        .child(gap())
        .child(gap())
}

fn menu() -> View {
    let rows = ["Profile", "Billing", "Settings", "Team", "Support"];
    around(DropdownMenu::new(button("actions")).entries(rows.map(MenuEntry::new)))
}

fn combobox() -> View {
    let rows = ["Apple", "Banana", "Blueberry", "Grapes", "Pineapple"];
    around(
        rows.into_iter()
            .fold(Combobox::new("fruit"), Combobox::item),
    )
}

fn popover() -> View {
    around(
        Popover::new("details", "Details")
            .child(button("inside"))
            .child(button("more")),
    )
}

/// A card that a press opens, with a link as its first control. The two are
/// side by side: one under the other, the card turns over near the edge.
fn card() -> View {
    let row = View::new()
        .class("flex gap-6")
        .child(Button::new("inside").link("#inside"))
        .child(button("more"));
    around(
        HoverCard::with_trigger(button("who"))
            .child(row)
            .open_on_press(true),
    )
}

fn links() -> View {
    let pages = ["one", "two", "three", "four"]
        .map(|name| NavigationMenuLink::new(name, format!("#{name}")));
    around(NavigationMenu::new("pages").group(NavigationMenuGroup::new("things").links(pages)))
}

/// A control of `kind` first, far above the rest.
fn first(kind: &str) -> View {
    let column = View::new().class("flex flex-col items-start p-6");
    let column = match kind {
        "link" => column.child(Button::new("link").link("#elsewhere")),
        "slider" => column.child(Slider::new().max(100.0).values([50.0]).class("w-64")),
        "file" => column.child(
            TextField::new("")
                .placeholder("picture")
                .accessible_name("picture")
                .kind(TextFieldKind::File)
                .class("w-64"),
        ),
        _ => column.child(field("name")),
    };
    column
        .child(gap())
        .child(gap())
        .child(gap())
        .child(button("last"))
        .child(gap())
        .child(gap())
}

/// A Select between two buttons that show with it, or with nothing after it.
fn select(last: bool) -> View {
    let column = View::new()
        .class("flex flex-col items-start gap-6 p-6")
        .child(gap())
        .child(gap())
        .child(gap())
        .child(button("above"))
        .child(fruit());
    if last {
        return column;
    }
    column
        .child(button("below"))
        .child(gap())
        .child(gap())
        .child(gap())
}

pub(super) fn examples() -> View {
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    let content = query
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix("content="));
    match content {
        Some("areas") => areas(),
        Some("editor") => editors(),
        Some("dialog") => dialog(),
        Some("ends") => ends(),
        Some("calendar") => calendar(),
        Some("menu") => menu(),
        Some("combobox") => combobox(),
        Some("popover") => popover(),
        Some("links") => links(),
        Some("card") => card(),
        Some("select") => select(false),
        Some("select-last") => select(true),
        Some(content) if content.starts_with("first-") => first(&content["first-".len()..]),
        _ => controls(),
    }
}

fn controls() -> View {
    View::new()
        .class("flex flex-col items-start p-6")
        .child(button("first"))
        .child(gap())
        .child(field("name"))
        .child(gap())
        .child(Button::new("link").link("#elsewhere"))
        .child(gap())
        .child(Slider::new().max(100.0).values([50.0]).class("w-64"))
        .child(gap())
        .child(fruit())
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
        .child(button("last"))
}
