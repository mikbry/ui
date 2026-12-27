use mikui_core::components::{
    Checkbox, Field, FieldGroup, FieldOrientation, FieldSet, RadioGroup, Select, TextField,
    Textarea, View,
};

/// The same controls and validation messages in all three catalogues.
pub fn field_example() -> View {
    let details = FieldGroup::new()
        .child(
            Field::new(
                "Display name",
                TextField::new("").id("profile-name").placeholder("Ada"),
            )
            .orientation(FieldOrientation::Responsive)
            .description("This name appears on your public profile."),
        )
        .child(
            Field::new("Email", TextField::new("ada").id("profile-email"))
                .description("Used for account recovery.")
                .errors(["Include an at sign.", "Enter a domain."]),
        )
        .child(Field::new("Plan", TextField::new("Personal").id("profile-plan")).disabled(true))
        .child(
            Field::new(
                "Bio",
                Textarea::new("")
                    .id("profile-bio")
                    .rows(2)
                    .placeholder("About you"),
            )
            .description("Write a short introduction."),
        )
        .child(
            Field::new(
                "Language",
                Select::new()
                    .id("profile-language")
                    .option("English")
                    .option("French")
                    .selected(0),
            )
            .description("Used for notifications."),
        )
        .child(
            Field::new(
                "Visibility",
                RadioGroup::new()
                    .id("profile-visibility")
                    .option("Public")
                    .option("Private")
                    .selected(0),
            )
            .description("Choose who can see your bio."),
        )
        .separator()
        .child(
            Field::new("Weekly digest", Checkbox::new().id("profile-digest"))
                .orientation(FieldOrientation::Horizontal)
                .description("Receive a summary every Monday."),
        );
    View::new()
        .class("flex flex-col max-w-4xl")
        .child(FieldSet::new("Profile", details))
}
