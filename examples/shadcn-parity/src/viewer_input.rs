//! Shared compositions for the pinned Base UI Input examples.

use mikui_core::components::{
    field::FieldWidth, text_field::TextFieldKind, Badge, BadgeVariant, Button, ButtonGroup,
    ButtonSize, Field, FieldGroup, Form, Icon, IconLabel, InputGroup, InputGroupAlign, Select,
    SelectOption, TextField, View,
};
use mikui_core::headless::ButtonVariant;

use super::{
    viewer_button::button,
    viewer_icons::{document, INFO},
    viewer_rows::Rows,
    viewer_rtl::localized,
};

fn input(id: &str, placeholder: &str, kind: TextFieldKind) -> TextField {
    TextField::new("")
        .id(id)
        .placeholder(placeholder)
        .kind(kind)
}

fn api_key(id: &str, label: &str, description: &str) -> Field {
    Field::new(label, input(id, "sk-...", TextFieldKind::Password))
        .description(description)
        .width(FieldWidth::Xs)
}

fn demo() -> Field {
    api_key(
        "input-demo-api-key",
        "API Key",
        "Your API key is encrypted and stored securely.",
    )
}

fn basic() -> FieldGroup {
    FieldGroup::new().width(FieldWidth::Xs).editor(
        input("input-basic", "Enter text", TextFieldKind::Text).accessible_name("Enter text"),
    )
}

fn field() -> Field {
    Field::new(
        "Username",
        input(
            "input-field-username",
            "Enter your username",
            TextFieldKind::Text,
        ),
    )
    .description("Choose a unique username for your account.")
    .width(FieldWidth::Xs)
}

fn outline(label: &str) -> Button {
    button(label, ButtonVariant::Outline, ButtonSize::Default)
}

fn fieldgroup() -> FieldGroup {
    FieldGroup::new()
        .width(FieldWidth::Xs)
        .child(Field::new(
            "Name",
            input("fieldgroup-name", "Jordan Lee", TextFieldKind::Text),
        ))
        .child(
            Field::new(
                "Email",
                input("fieldgroup-email", "name@example.com", TextFieldKind::Email),
            )
            .description("We'll send updates to this address."),
        )
        .group(
            FieldGroup::new()
                .horizontal()
                .content(outline("Reset"))
                .content(button("Submit", ButtonVariant::Primary, ButtonSize::Default).submit()),
        )
}

fn disabled() -> Field {
    Field::new(
        "Email",
        input("input-demo-disabled", "Email", TextFieldKind::Email),
    )
    .description("This field is currently disabled.")
    .disabled(true)
    .width(FieldWidth::Xs)
}

fn invalid() -> Field {
    Field::new(
        "Invalid Input",
        input("input-invalid", "Error", TextFieldKind::Text),
    )
    .description("This field contains validation errors.")
    .invalid(true)
    .width(FieldWidth::Xs)
}

fn file() -> Field {
    Field::new("Picture", input("picture", "", TextFieldKind::File))
        .description("Select a picture to upload.")
        .width(FieldWidth::Xs)
}

fn inline() -> FieldGroup {
    FieldGroup::new()
        .horizontal()
        .width(FieldWidth::Xs)
        .editor(input("input-inline", "Search...", TextFieldKind::Search).accessible_name("Search"))
        .content(button(
            "Search",
            ButtonVariant::Primary,
            ButtonSize::Default,
        ))
}

fn grid() -> FieldGroup {
    FieldGroup::new()
        .columns()
        .width(FieldWidth::Sm)
        .child(Field::new(
            "First Name",
            input("first-name", "Jordan", TextFieldKind::Text),
        ))
        .child(Field::new(
            "Last Name",
            input("last-name", "Lee", TextFieldKind::Text),
        ))
}

fn required() -> Field {
    Field::new(
        "Required Field",
        input(
            "input-required",
            "This field is required",
            TextFieldKind::Text,
        ),
    )
    .required_indicator()
    .description("This field must be filled out.")
    .width(FieldWidth::Xs)
}

fn badge() -> Field {
    Field::new(
        "Webhook URL",
        input(
            "input-badge",
            "https://api.example.com/webhook",
            TextFieldKind::Url,
        ),
    )
    .label_badge(Badge::new("Beta").variant(BadgeVariant::Secondary))
    .width(FieldWidth::Xs)
}

fn input_group() -> Field {
    Field::new(
        "Website URL",
        InputGroup::new(input("input-group-url", "example.com", TextFieldKind::Text))
            .addon(InputGroupAlign::InlineStart, "https://")
            .addon_icon(
                InputGroupAlign::InlineEnd,
                Icon::from_document(document(INFO), IconLabel::Decorative),
            ),
    )
    .width(FieldWidth::Xs)
}

fn button_group() -> Field {
    Field::new(
        "Search",
        ButtonGroup::new()
            .input(input(
                "input-button-group",
                "Type to search...",
                TextFieldKind::Text,
            ))
            .child(outline("Search")),
    )
    .width(FieldWidth::Xs)
}

fn country() -> Select {
    let countries = [
        ("us", "United States"),
        ("uk", "United Kingdom"),
        ("ca", "Canada"),
    ];
    Select::new()
        .id("form-country")
        .group(
            "",
            countries.map(|(value, label)| SelectOption::new(value, label)),
        )
        .selected(0)
}

fn form() -> Form {
    Form::new(
        FieldGroup::new()
            .child(
                Field::new(
                    "Name",
                    input("form-name", "Evil Rabbit", TextFieldKind::Text),
                )
                .required(true),
            )
            .child(
                Field::new(
                    "Email",
                    input("form-email", "john@example.com", TextFieldKind::Email),
                )
                .description("We'll never share your email with anyone."),
            )
            .group(
                FieldGroup::new()
                    .columns()
                    .child(Field::new(
                        "Phone",
                        input("form-phone", "+1 (555) 123-4567", TextFieldKind::Tel),
                    ))
                    .child(Field::new("Country", country())),
            )
            .child(Field::new(
                "Address",
                input("form-address", "123 Main St", TextFieldKind::Text),
            ))
            .group(
                FieldGroup::new()
                    .horizontal()
                    .content(outline("Cancel"))
                    .content(
                        button("Submit", ButtonVariant::Primary, ButtonSize::Default).submit(),
                    ),
            ),
    )
    .width(FieldWidth::Sm)
}

fn rtl() -> View {
    localized(|language| {
        let (label, description) = match language {
            "en" => ("API Key", "Your API key is encrypted and stored securely."),
            "he" => ("מפתח API", "מפתח ה-API שלך מוצפן ונשמר בצורה מאובטחת."),
            _ => ("مفتاح API", "مفتاح API الخاص بك مشفر ومخزن بأمان."),
        };
        View::new()
            .class("w-full flex flex-col items-center")
            .child(api_key("input-rtl-api-key", label, description))
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-input-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("field", field())
        .sample("fieldgroup", fieldgroup())
        .sample("disabled", disabled())
        .sample("invalid", invalid())
        .sample("file", file())
        .sample("inline", inline())
        .sample("grid", grid())
        .sample("required", required())
        .sample("badge", badge())
        .sample("input-group", input_group())
        .sample("button-group", button_group())
        .sample("form", form())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn shared_input_examples_mount_all_rows_with_native_input_kinds() {
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    assert_eq!(
        tree.nodes()
            .filter(|node| node
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "sample-row"))
            .count(),
        15
    );
    for (id, kind) in [
        ("input-demo-api-key", TextFieldKind::Password),
        ("picture", TextFieldKind::File),
        ("input-inline", TextFieldKind::Search),
        ("input-badge", TextFieldKind::Url),
        ("form-phone", TextFieldKind::Tel),
    ] {
        assert!(
            tree.nodes().any(|node| {
                matches!(&node.kind, NodeKind::TextField(input)
                if input.id.as_deref() == Some(id) && input.kind == kind)
            }),
            "{id} should expose {kind:?}"
        );
    }
}
