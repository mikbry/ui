use mikui_core::components::{
    Checkbox, Field, FieldGroup, FieldOrientation, FieldSet, Table, TableCell, TableRow, Text, View,
};

use super::{viewer_rows::Rows, viewer_rtl::localized};

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-checkbox-rows.json"))
        .sample("demo", demo())
        .sample("invalid", invalid())
        .sample("basic", basic())
        .sample("description", description())
        .sample("disabled", disabled())
        .sample("group", group())
        .sample("table", table())
        .sample("rtl", rtl())
        .finish()
}

struct Copy {
    terms: &'static str,
    terms_help: &'static str,
    notifications: &'static str,
    notifications_help: &'static str,
}

const ENGLISH: Copy = Copy {
    terms: "Accept terms and conditions",
    terms_help: "By clicking this checkbox, you agree to the terms.",
    notifications: "Enable notifications",
    notifications_help: "You can enable or disable notifications at any time.",
};

const ARABIC: Copy = Copy {
    terms: "قبول الشروط والأحكام",
    terms_help: "بالنقر على هذا المربع، فإنك توافق على الشروط.",
    notifications: "تفعيل الإشعارات",
    notifications_help: "يمكنك تفعيل أو إلغاء تفعيل الإشعارات في أي وقت.",
};

const HEBREW: Copy = Copy {
    terms: "קבל תנאים והגבלות",
    terms_help: "על ידי לחיצה על תיבת הסימון הזו, אתה מסכים לתנאים.",
    notifications: "הפעל התראות",
    notifications_help: "אתה יכול להפעיל או להשבית התראות בכל עת.",
};

fn field(label: &str, check: Checkbox) -> Field {
    Field::new(label, check.nova()).orientation(FieldOrientation::Horizontal)
}

fn options(copy: &Copy, suffix: &str) -> FieldGroup {
    FieldGroup::new()
        .class("w-full max-w-96")
        .child(field(
            copy.terms,
            Checkbox::new().id(format!("terms-checkbox{suffix}")),
        ))
        .child(
            field(
                copy.terms,
                Checkbox::new()
                    .default_checked(true)
                    .id(format!("terms-checkbox-2{suffix}")),
            )
            .description(copy.terms_help),
        )
        .child(
            field(
                copy.notifications,
                Checkbox::new().id(format!("toggle-checkbox{suffix}")),
            )
            .disabled(true),
        )
        .child(
            field(
                copy.notifications,
                Checkbox::new().id(format!("toggle-checkbox-2{suffix}")),
            )
            .description(copy.notifications_help)
            .checkbox_card(),
        )
}

fn demo() -> FieldGroup {
    options(&ENGLISH, "")
}

fn invalid() -> FieldGroup {
    FieldGroup::new().class("w-56").child(
        field(
            ENGLISH.terms,
            Checkbox::new().id("terms-checkbox-invalid").invalid(true),
        )
        .invalid(true),
    )
}

fn basic() -> FieldGroup {
    FieldGroup::new().class("w-56").child(field(
        ENGLISH.terms,
        Checkbox::new().id("terms-checkbox-basic"),
    ))
}

fn description() -> FieldGroup {
    FieldGroup::new().class("w-72").child(
        field(
            ENGLISH.terms,
            Checkbox::new()
                .id("terms-checkbox-desc")
                .default_checked(true),
        )
        .description("By clicking this checkbox, you agree to the terms and conditions."),
    )
}

fn disabled() -> FieldGroup {
    FieldGroup::new().class("w-56").child(
        field(
            ENGLISH.notifications,
            Checkbox::new()
                .id("toggle-checkbox-disabled")
                .disabled(true),
        )
        .disabled(true),
    )
}

fn group() -> View {
    let choices = [
        (
            "finder-pref-9k2-hard-disks-ljj-checkbox",
            "Hard disks",
            true,
        ),
        (
            "finder-pref-9k2-external-disks-1yg-checkbox",
            "External disks",
            true,
        ),
        (
            "finder-pref-9k2-cds-dvds-fzt-checkbox",
            "CDs, DVDs, and iPods",
            false,
        ),
        (
            "finder-pref-9k2-connected-servers-6l2-checkbox",
            "Connected servers",
            false,
        ),
    ];
    let fields = choices.into_iter().fold(
        FieldGroup::new().class("gap-3"),
        |group, (id, name, checked)| {
            group.child(
                field(name, Checkbox::new().id(id).default_checked(checked))
                    .label_class("font-normal"),
            )
        },
    );
    View::new().class("w-full max-w-96 flex flex-col").child(
        FieldSet::new("Show these items on the desktop:", fields)
            .compact_legend(true)
            .description("Select the items you want to show on the desktop."),
    )
}

fn table() -> View {
    let people = [
        ("Sarah Chen", "sarah.chen@example.com", "Admin"),
        ("Marcus Rodriguez", "marcus.rodriguez@example.com", "User"),
        ("Priya Patel", "priya.patel@example.com", "User"),
        ("David Kim", "david.kim@example.com", "Editor"),
    ];
    let table = Table::new().header(
        TableRow::new()
            .cell(
                TableCell::header().class("w-8").child(
                    Checkbox::new()
                        .nova()
                        .id("select-all-checkbox")
                        .accessible_name("Select all rows")
                        .select_all_rows(),
                ),
            )
            .cell(TableCell::header_text("Name"))
            .cell(TableCell::header_text("Email"))
            .cell(TableCell::header_text("Role")),
    );
    let table =
        people
            .into_iter()
            .enumerate()
            .fold(table, |table, (index, (name, email, role))| {
                table.row(
                    TableRow::new()
                        .cell(
                            TableCell::new().child(
                                Checkbox::new()
                                    .nova()
                                    .id(format!("row-{}-checkbox", index + 1))
                                    .accessible_name(format!("Select {name}"))
                                    .default_checked(index == 0)
                                    .select_table_row(),
                            ),
                        )
                        .cell(TableCell::new().child(Text::new(name).class("text-sm font-medium")))
                        .cell(TableCell::text(email))
                        .cell(TableCell::text(role)),
                )
            });
    View::new()
        .class("w-full flex flex-col px-2 overflow-x-auto")
        .child(table)
}

fn rtl() -> View {
    localized(|language| {
        let copy = match language {
            "he" => &HEBREW,
            "ar" => &ARABIC,
            _ => &ENGLISH,
        };
        View::new()
            .class("w-full flex flex-col items-center")
            .child(options(copy, "-rtl"))
    })
}
