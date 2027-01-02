//! Applications that publish what no component page does, one for each group
//! of things, so that a stored file stays short. The views use only the public
//! API of `mikui`. Nothing here builds a splitter: the API has no component for one.

use mikui::{
    AlertDialog, Button, Checkbox, Dialog, DropdownMenu, Image, MenuEntry, MikuiError,
    NavigationMenu, NavigationMenuLink, Progress, RadioGroup, RadioItem, Slider, SliderOrientation,
    TabItem, Tabs, Text, TextField, TextFieldKind, TextVariant, Tooltip, View, Window,
};

use mikui_core::application::Application;

/// What the password field holds before a step writes to it. Made up.
pub const PASSWORD_AT_START: &str = "Jm4&rT8";

fn heading(text: &str) -> Text {
    Text::new(text).variant(TextVariant::Heading2)
}

fn tabs() -> View {
    View::new().child(
        Tabs::new()
            .item(TabItem::new("Account").content(Text::new("Account panel")))
            .item(TabItem::new("Billing").content(Text::new("Billing panel")))
            .item(
                TabItem::new("Team")
                    .disabled(true)
                    .content(Text::new("Team panel")),
            ),
    )
}

fn dialog() -> View {
    View::new().child(
        Dialog::new("Edit profile", "Profile")
            .description("Change how your name is shown.")
            .footer_close(Button::new("Discard")),
    )
}

fn alert_dialog() -> View {
    View::new().child(
        AlertDialog::new("Delete file")
            .title("Delete the file?")
            .description("This cannot be undone.")
            .cancel_label("Keep")
            .action_label("Delete"),
    )
}

fn tooltip() -> View {
    View::new()
        .class("p-16")
        .child(Tooltip::new("Saves the draft").trigger(Button::new("Save").on_press(|| {})))
}

fn links() -> View {
    View::new().child(
        NavigationMenu::new("Site")
            .link(NavigationMenuLink::new("Home", "/").current(true))
            .link(NavigationMenuLink::new("Guides", "/guides")),
    )
}

fn headings() -> View {
    View::new()
        .child(Text::new("First level").variant(TextVariant::Heading1))
        .child(Text::new("Third level").variant(TextVariant::Heading3))
}

fn progress() -> View {
    View::new()
        .class("flex flex-col gap-4 p-4")
        .child(Progress::new("Upload").max(5.0).value(2.0))
        .child(Progress::new("Search").value(None))
}

fn mixed() -> View {
    View::new().child(
        Checkbox::new()
            .indeterminate(true)
            .accessible_name("Select all"),
    )
}

fn password() -> View {
    View::new().class("p-4").child(
        TextField::new(PASSWORD_AT_START)
            .kind(TextFieldKind::Password)
            .accessible_name("Password"),
    )
}

fn menu() -> View {
    View::new().child(DropdownMenu::new(Button::new("Actions")).entries([
        MenuEntry::new("Rename"),
        MenuEntry::new("Share").submenu([MenuEntry::new("Email"), MenuEntry::new("Copy link")]),
        MenuEntry::new("Show grid").checkbox(true),
        MenuEntry::new("Archive").disabled(true),
    ]))
}

fn image() -> View {
    let picture =
        Image::from_encoded(include_bytes!("../../../shadcn-parity/assets/shadcn1.png").as_slice())
            .expect("the picture of the repository")
            .alt("A portrait in black and white")
            .class("w-32 h-32");
    View::new().child(picture)
}

/// A group of radios without a name, and one with a name.
fn radios() -> View {
    View::new()
        .class("flex flex-col gap-4 p-4")
        .child(heading("Delivery"))
        .child(RadioGroup::new().option("Post").option("Courier"))
        .child(
            RadioGroup::fields("Speed")
                .fieldset("How fast the parcel goes")
                .item(RadioItem::new("standard", "Standard"))
                .item(RadioItem::new("express", "Express"))
                .default_value("standard"),
        )
}

/// A vertical slider with two thumbs.
fn range() -> View {
    View::new().class("p-4 h-64").child(
        Slider::new()
            .orientation(SliderOrientation::Vertical)
            .max(100.0)
            .values([20.0, 80.0])
            .thumb_labels(["Lowest", "Highest"]),
    )
}

/// The application named `name`.
pub fn application(name: &str) -> Result<Application, MikuiError> {
    let view: fn() -> View = match name {
        "extra-tabs" => tabs,
        "extra-dialog" => dialog,
        "extra-alert-dialog" => alert_dialog,
        "extra-tooltip" => tooltip,
        "extra-links" => links,
        "extra-headings" => headings,
        "extra-progress" => progress,
        "extra-checkbox" => mixed,
        "extra-password" => password,
        "extra-menu" => menu,
        "extra-radios" => radios,
        "extra-range" => range,
        "extra-image" => image,
        _ => panic!("no application has the name {name:?}"),
    };
    Ok(Application::new().window(Window::new().view(move |_| view())))
}
