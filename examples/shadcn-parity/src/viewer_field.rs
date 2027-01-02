//! Shared compositions for the pinned Base UI Field examples.

use mikui_core::components::{
    field::{FieldOrientation, FieldWidth},
    slider::RangeSlider,
    text_field::TextFieldKind,
    ButtonSize, Checkbox, Field, FieldGroup, FieldSet, RadioCards, RadioGroup, Select,
    SelectOption, Switch, TextField, Textarea, View,
};
use mikui_core::headless::ButtonVariant;

use super::{
    viewer_button::button,
    viewer_rows::Rows,
    viewer_rtl::{centered, localized},
};

struct CheckoutCopy {
    payment: &'static str,
    secure: &'static str,
    name: &'static str,
    number: &'static str,
    number_description: &'static str,
    month: &'static str,
    month_placeholder: &'static str,
    month_names: [&'static str; 12],
    year: &'static str,
    billing: &'static str,
    billing_description: &'static str,
    shipping: &'static str,
    comments: &'static str,
    comments_placeholder: &'static str,
    submit: &'static str,
    cancel: &'static str,
}

const MONTHS: [&str; 12] = [
    "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12",
];
const ENGLISH: CheckoutCopy = CheckoutCopy {
    payment: "Payment Method",
    secure: "All transactions are secure and encrypted",
    name: "Name on Card",
    number: "Card Number",
    number_description: "Enter your 16-digit card number",
    month: "Month",
    month_placeholder: "MM",
    month_names: MONTHS,
    year: "Year",
    billing: "Billing Address",
    billing_description: "The billing address associated with your payment method",
    shipping: "Same as shipping address",
    comments: "Comments",
    comments_placeholder: "Add any additional comments",
    submit: "Submit",
    cancel: "Cancel",
};
const ARABIC: CheckoutCopy = CheckoutCopy {
    payment: "طريقة الدفع",
    secure: "جميع المعاملات آمنة ومشفرة",
    name: "الاسم على البطاقة",
    number: "رقم البطاقة",
    number_description: "أدخل رقم البطاقة المكون من 16 رقمًا",
    month: "الشهر",
    month_placeholder: "ش.ش",
    month_names: [
        "٠١", "٠٢", "٠٣", "٠٤", "٠٥", "٠٦", "٠٧", "٠٨", "٠٩", "١٠", "١١", "١٢",
    ],
    year: "السنة",
    billing: "عنوان الفوترة",
    billing_description: "عنوان الفوترة المرتبط بطريقة الدفع الخاصة بك",
    shipping: "نفس عنوان الشحن",
    comments: "تعليقات",
    comments_placeholder: "أضف أي تعليقات إضافية",
    submit: "إرسال",
    cancel: "إلغاء",
};
const HEBREW: CheckoutCopy = CheckoutCopy {
    payment: "אמצעי תשלום",
    secure: "כל העסקאות מאובטחות ומוצפנות",
    name: "שם על הכרטיס",
    number: "מספר כרטיס",
    number_description: "הזן את מספר הכרטיס בן 16 הספרות שלך",
    month: "חודש",
    month_placeholder: "MM",
    month_names: MONTHS,
    year: "שנה",
    billing: "כתובת חיוב",
    billing_description: "כתובת החיוב המשויכת לאמצעי התשלום שלך",
    shipping: "זהה לכתובת המשלוח",
    comments: "הערות",
    comments_placeholder: "הוסף הערות נוספות",
    submit: "שלח",
    cancel: "בטל",
};

fn input_control(id: impl Into<String>, placeholder: &str) -> TextField {
    TextField::new("").id(id).placeholder(placeholder)
}

/// The listed item without a value, then `items`, in one group without a
/// heading. The `Field`'s label names the Select.
fn options(
    placeholder: &str,
    items: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
) -> Select {
    let items = items
        .into_iter()
        .map(|(value, label)| SelectOption::new(value, label));
    Select::new().group(
        "",
        std::iter::once(SelectOption::without_value(placeholder)).chain(items),
    )
}

fn action_row(submit: &str, cancel: &str, orientation: FieldOrientation) -> FieldGroup {
    FieldGroup::new()
        .orientation(orientation)
        .content(button(submit, ButtonVariant::Primary, ButtonSize::Default))
        .content(button(cancel, ButtonVariant::Outline, ButtonSize::Default))
}

fn checkbox_row(label: &str, control: Checkbox) -> Field {
    Field::new(label, control)
        .orientation(FieldOrientation::Horizontal)
        .normal_label()
}

fn checkout(copy: &CheckoutCopy, suffix: &str) -> FieldGroup {
    let id = |pinned: &str| format!("{pinned}{suffix}");
    let month = options(
        copy.month_placeholder,
        MONTHS.into_iter().zip(copy.month_names),
    )
    .id(id("checkout-exp-month-ts6"));
    let year = options(
        "YYYY",
        (2024..=2029).map(|year| (year.to_string(), year.to_string())),
    )
    .id(id("checkout-7j9-exp-year-f59"));
    let card_details = FieldGroup::new()
        .columns()
        .child(Field::new(copy.month, month))
        .child(Field::new(copy.year, year))
        .child(Field::new("CVV", input_control(id("checkout-7j9-cvv"), "123")).required(true));
    let payment = FieldGroup::new()
        .child(
            Field::new(
                copy.name,
                input_control(id("checkout-7j9-card-name-43j"), "Evil Rabbit"),
            )
            .required(true),
        )
        .child(
            Field::new(
                copy.number,
                input_control(id("checkout-7j9-card-number-uw1"), "1234 5678 9012 3456"),
            )
            .required(true)
            .description(copy.number_description),
        )
        .group(card_details);
    FieldGroup::new()
        .width(FieldWidth::Md)
        .set(FieldSet::new(copy.payment, payment).description(copy.secure))
        .separator()
        .set(
            FieldSet::new(
                copy.billing,
                FieldGroup::new().child(checkbox_row(
                    copy.shipping,
                    Checkbox::new()
                        .id(id("checkout-7j9-same-as-shipping-wgm"))
                        .default_checked(true),
                )),
            )
            .description(copy.billing_description),
        )
        .set(FieldSet::without_legend(
            FieldGroup::new().child(Field::new(
                copy.comments,
                Textarea::new("")
                    .id(id("checkout-7j9-optional-comments"))
                    .placeholder(copy.comments_placeholder),
            )),
        ))
        .group(action_row(
            copy.submit,
            copy.cancel,
            FieldOrientation::Horizontal,
        ))
}

pub(super) fn demo() -> FieldGroup {
    checkout(&ENGLISH, "")
}

fn input() -> FieldSet {
    FieldSet::without_legend(
        FieldGroup::new()
            .child(
                Field::new("Username", input_control("username", "Max Leiter"))
                    .description("Choose a unique username for your account."),
            )
            .child(
                Field::new(
                    "Password",
                    input_control("password", "••••••••").kind(TextFieldKind::Password),
                )
                .description("Must be at least 8 characters long.")
                .description_before_control(),
            ),
    )
    .width(FieldWidth::Xs)
}

fn textarea() -> FieldSet {
    FieldSet::without_legend(
        FieldGroup::new().child(
            Field::new(
                "Feedback",
                Textarea::new("")
                    .id("feedback")
                    .placeholder("Your feedback helps us improve...")
                    .rows(4),
            )
            .description("Share your thoughts about our service."),
        ),
    )
    .width(FieldWidth::Xs)
}

fn select() -> Field {
    Field::new(
        "Department",
        options(
            "Choose department",
            [
                ("engineering", "Engineering"),
                ("design", "Design"),
                ("marketing", "Marketing"),
                ("sales", "Sales"),
                ("support", "Customer Support"),
                ("hr", "Human Resources"),
                ("finance", "Finance"),
                ("operations", "Operations"),
            ],
        ),
    )
    .description("Select your department or area of work.")
    .width(FieldWidth::Xs)
}

fn slider() -> FieldGroup {
    FieldGroup::new().width(FieldWidth::Xs).content(
        RangeSlider::new("Price Range", [200.0, 800.0])
            .min(0.0)
            .max(1000.0)
            .step(10.0)
            .description(|[low, high]| format!("Set your budget range (${low} - {high}).")),
    )
}

fn fieldset() -> FieldSet {
    FieldSet::new(
        "Address Information",
        FieldGroup::new()
            .child(Field::new(
                "Street Address",
                input_control("street", "123 Main St"),
            ))
            .group(
                FieldGroup::new()
                    .columns()
                    .child(Field::new("City", input_control("city", "New York")))
                    .child(Field::new("Postal Code", input_control("zip", "90502"))),
            ),
    )
    .description("We need your address to deliver your order.")
    .width(FieldWidth::Sm)
}

fn checkbox() -> FieldGroup {
    let desktop = [
        ("finder-pref-9k2-hard-disks-ljj", "Hard disks"),
        ("finder-pref-9k2-external-disks-1yg", "External disks"),
        ("finder-pref-9k2-cds-dvds-fzt", "CDs, DVDs, and iPods"),
        ("finder-pref-9k2-connected-servers-6l2", "Connected servers"),
    ]
    .into_iter()
    // Not `compact`: the reference does not mark this group as a checkbox group.
    .fold(FieldGroup::new().class("gap-3"), |group, (id, label)| {
        group.child(checkbox_row(label, Checkbox::new().id(id)))
    });
    FieldGroup::new()
        .width(FieldWidth::Xs)
        .set(
            FieldSet::new("Show these items on the desktop", desktop)
                .compact_legend(true)
                .description("Select the items you want to show on the desktop."),
        )
        .separator()
        .child(
            Field::new(
                "Sync Desktop & Documents folders",
                Checkbox::new().id("finder-pref-9k2-sync-folders-nep").default_checked(true),
            )
            .orientation(FieldOrientation::Horizontal)
            .description("Your Desktop & Documents folders are being synced with iCloud Drive. You can access them from other devices."),
        )
}

fn radio() -> FieldSet {
    FieldSet::new(
        "Subscription Plan",
        FieldGroup::new().content(
            RadioGroup::new()
                .option("Monthly ($9.99/month)")
                .option("Yearly ($99.99/year)")
                .option("Lifetime ($299.99)")
                .selected(0),
        ),
    )
    .description("Yearly and lifetime plans offer significant savings.")
    .compact_legend(true)
    .width(FieldWidth::Xs)
}

fn switch() -> Field {
    Field::new("Multi-factor authentication", Switch::new().id("2fa"))
        .orientation(FieldOrientation::Horizontal)
        .class("w-fit")
}

fn choice_card() -> FieldSet {
    FieldSet::new(
        "Compute Environment",
        FieldGroup::new().content(
            RadioCards::new("Compute Environment")
                .option("Kubernetes", "Run GPU workloads on a K8s cluster.")
                .option("Virtual Machine", "Access a cluster to run GPU workloads.")
                .selected(0),
        ),
    )
    .description("Select the compute environment for your cluster.")
    .compact_legend(true)
    .width(FieldWidth::Xs)
}

fn group() -> FieldGroup {
    FieldGroup::new()
        .width(FieldWidth::Xs)
        .set(
            FieldSet::new(
                "Responses",
                FieldGroup::new().compact().child(checkbox_row(
                    "Push notifications",
                    Checkbox::new().id("push").default_checked(true).disabled(true),
                )),
            )
            .description("Get notified when ChatGPT responds to requests that take time, like research or image generation.")
            .compact_legend(true),
        )
        .separator()
        .set(
            FieldSet::new(
                "Tasks",
                FieldGroup::new()
                    .compact()
                    .child(checkbox_row("Push notifications", Checkbox::new().id("push-tasks")))
                    .child(checkbox_row("Email notifications", Checkbox::new().id("email-tasks"))),
            )
            .description_link(
                "Get notified when tasks you've created have updates. ",
                "Manage tasks",
                "#",
            )
            .compact_legend(true),
        )
}

fn rtl() -> View {
    localized(|language| {
        let copy = match language {
            "he" => &HEBREW,
            "en" => &ENGLISH,
            _ => &ARABIC,
        };
        centered(checkout(copy, "-rtl"))
    })
}

fn responsive() -> FieldSet {
    FieldSet::new(
        "Profile",
        FieldGroup::new()
            .child(
                Field::new("Name", input_control("name", "Evil Rabbit"))
                    .orientation(FieldOrientation::Responsive)
                    .description("Provide your full name for identification")
                    .required(true),
            )
            .group(action_row("Submit", "Cancel", FieldOrientation::Responsive)),
    )
    .description("Fill in your profile information.")
    .width(FieldWidth::Lg)
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-field-rows.json"))
        .sample("demo", demo())
        .sample("input", input())
        .sample("textarea", textarea())
        .sample("select", select())
        .sample("slider", slider())
        .sample("fieldset", fieldset())
        .sample("checkbox", checkbox())
        .sample("radio", radio())
        .sample("switch", switch())
        .sample("choice-card", choice_card())
        .sample("group", group())
        .sample("rtl", rtl())
        .sample("responsive", responsive())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn all_field_examples_mount() {
        let app = Mikui::new().child(examples());
        assert_eq!(
            app.tree()
                .nodes()
                .filter(|node| {
                    node.class
                        .raw()
                        .split_whitespace()
                        .any(|token| token == "sample-row")
                })
                .count(),
            13
        );
    }

    #[test]
    fn checkout_localizations_keep_distinct_required_input_ids() {
        for (copy, suffix) in [(&ENGLISH, ""), (&ARABIC, "-rtl"), (&HEBREW, "-rtl")] {
            let app = Mikui::new().child(checkout(copy, suffix));
            let required_ids = app
                .tree()
                .nodes()
                .filter_map(|node| match &node.kind {
                    NodeKind::TextField(props) if props.required => props.id.as_deref(),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                required_ids,
                [
                    format!("checkout-7j9-card-name-43j{suffix}"),
                    format!("checkout-7j9-card-number-uw1{suffix}"),
                    format!("checkout-7j9-cvv{suffix}"),
                ],
            );
        }
    }

    #[test]
    fn password_example_mounts_password_input() {
        let app = Mikui::new().child(input());
        assert!(app.tree().nodes().any(|node| {
            matches!(&node.kind, NodeKind::TextField(props)
                if props.id.as_deref() == Some("password") && props.kind == TextFieldKind::Password)
        }));
    }

    #[test]
    fn field_examples_mount_checkbox_defaults_and_an_empty_department_option() {
        let notification_fields = Mikui::new().child(group());
        let notifications = notification_fields
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props } if type_name == "checkbox" => Some((
                    props["id"].as_str().unwrap(),
                    props["checked"].as_bool().unwrap(),
                    props["disabled"].as_bool().unwrap(),
                )),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            notifications,
            [
                ("push", true, true),
                ("push-tasks", false, false),
                ("email-tasks", false, false),
            ]
        );

        let department = Mikui::new().child(select());
        assert!(department.tree().nodes().any(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, props }
                if type_name == "select"
                    && props["selected"] == 0
                    && props["options"][0] == "Choose department"
                    && props["option_meta"][0]["value"] == "")
        }));
    }

    #[test]
    fn responsive_profile_layout_moves_the_controls_between_rows_and_columns() {
        use mikui_graphics::{walk_app_tree, BlendSpace, Size, WalkOptions, WgpuRendererRegistry};
        use mikui_runtime::FieldSlot;
        use mikui_text::BitmapTextSystem;
        use std::collections::HashMap;

        let app = Mikui::new().child(responsive());
        let tree = app.tree();
        let label = tree
            .nodes()
            .find(|node| tree.field_slot(node.id) == Some(FieldSlot::Label))
            .unwrap()
            .id;
        let control = tree
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::TextField(_)))
            .unwrap()
            .id;
        let actions = tree
            .nodes()
            .filter(|node| matches!(&node.kind, NodeKind::Button(_)))
            .map(|node| node.id)
            .collect::<Vec<_>>();
        let text = BitmapTextSystem::new();
        let registry = WgpuRendererRegistry::with_defaults();
        for (width, stacked) in [(400.0, true), (512.0, false)] {
            let options = WalkOptions {
                viewport: Size::new(width, 360.0),
                theme: crate::light_theme(),
                text_system: &text,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &HashMap::new(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::SrgbDirect,
            };
            let output = walk_app_tree(tree, &registry, &options).unwrap();
            let rect = |id| {
                output
                    .layouts
                    .iter()
                    .find(|layout| layout.node == id)
                    .unwrap()
                    .rect
            };
            let (label, input) = (rect(label), rect(control));
            let (submit, cancel) = (rect(actions[0]), rect(actions[1]));
            if stacked {
                assert!(input.origin.y >= label.height_end());
                assert!(cancel.origin.y >= submit.height_end());
            } else {
                assert!(input.origin.x >= label.width_end());
                assert!(cancel.origin.x >= submit.width_end());
            }
        }
    }
}
