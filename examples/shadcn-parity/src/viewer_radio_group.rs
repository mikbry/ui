//! The seven Radio Group examples. The locale picker remounts the comparison pane.
use super::{viewer_rows::Rows, viewer_rtl::localized_with_query};
use mikui_core::components::{RadioFields, RadioGroup, RadioItem, View};
use std::{cell::Cell, rc::Rc};

fn demo() -> RadioFields {
    RadioGroup::fields("Spacing")
        .simple_labels(true)
        .default_value("comfortable")
        .item(RadioItem::new("default", "Default").id("r1"))
        .item(RadioItem::new("comfortable", "Comfortable").id("r2"))
        .item(RadioItem::new("compact", "Compact").id("r3"))
}

const SPACING: [&str; 3] = ["default", "comfortable", "compact"];
const ENGLISH: [(&str, &str); 3] = [
    ("Default", "Standard spacing for most use cases."),
    ("Comfortable", "More space between elements."),
    ("Compact", "Minimal spacing for dense layouts."),
];

fn spacing(ids: [&str; 3], labels: [(&str, &str); 3]) -> RadioFields {
    SPACING.into_iter().zip(ids).zip(labels).fold(
        RadioGroup::fields("Spacing"),
        |group, ((value, id), (title, description))| {
            group.item(RadioItem::new(value, title).id(id).description(description))
        },
    )
}

fn description() -> RadioFields {
    spacing(["desc-r1", "desc-r2", "desc-r3"], ENGLISH).default_value("comfortable")
}

fn choice_card() -> RadioFields {
    RadioGroup::fields("Plan")
        .choice_cards(true)
        .default_value("plus")
        .item(
            RadioItem::new("plus", "Plus")
                .id("plus-plan")
                .description("For individuals and small teams."),
        )
        .item(
            RadioItem::new("pro", "Pro")
                .id("pro-plan")
                .description("For growing businesses."),
        )
        .item(
            RadioItem::new("enterprise", "Enterprise")
                .id("enterprise-plan")
                .description("For large teams and enterprises."),
        )
}

fn fieldset() -> RadioFields {
    RadioGroup::fields("Subscription Plan")
        .fieldset("Yearly and lifetime plans offer significant savings.")
        .default_value("monthly")
        .item(RadioItem::new("monthly", "Monthly ($9.99/month)").id("plan-monthly"))
        .item(RadioItem::new("yearly", "Yearly ($99.99/year)").id("plan-yearly"))
        .item(RadioItem::new("lifetime", "Lifetime ($299.99)").id("plan-lifetime"))
}

fn disabled() -> RadioFields {
    RadioGroup::fields("Options")
        .default_value("option2")
        .item(
            RadioItem::new("option1", "Disabled")
                .id("disabled-1")
                .disabled(true),
        )
        .item(RadioItem::new("option2", "Option 2").id("disabled-2"))
        .item(RadioItem::new("option3", "Option 3").id("disabled-3"))
}

fn invalid() -> RadioFields {
    RadioGroup::fields("Notification Preferences")
        .fieldset("Choose how you want to receive notifications.")
        .default_value("email")
        .item(
            RadioItem::new("email", "Email only")
                .id("invalid-email")
                .invalid(true),
        )
        .item(
            RadioItem::new("sms", "SMS only")
                .id("invalid-sms")
                .invalid(true),
        )
        .item(
            RadioItem::new("both", "Both Email & SMS")
                .id("invalid-both")
                .invalid(true),
        )
}

fn saved_spacing(query: &str) -> &'static str {
    query
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| {
            let value = pair.strip_prefix("spacing=")?;
            SPACING.into_iter().find(|&option| value == option)
        })
        .unwrap_or("comfortable")
}
fn query_with_spacing(query: &str, value: &str) -> String {
    let mut params: Vec<_> = query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty() && pair.split('=').next() != Some("spacing"))
        .collect();
    let spacing = format!("spacing={value}");
    params.push(&spacing);
    format!("?{}", params.join("&"))
}
fn rtl() -> View {
    #[cfg(target_arch = "wasm32")]
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    #[cfg(not(target_arch = "wasm32"))]
    let query = String::new();
    let selected = Rc::new(Cell::new(saved_spacing(&query)));
    let change = Rc::clone(&selected);
    localized_with_query(
        |language| {
            let labels = match language {
                "en" => ENGLISH,
                "he" => [
                    ("ברירת מחדל", "ריווח סטנדרטי לרוב מקרי השימוש."),
                    ("נוח", "יותר מקום בין האלמנטים."),
                    ("קומפקטי", "ריווח מינימלי לפריסות צפופות."),
                ],
                _ => [
                    ("افتراضي", "تباعد قياسي لمعظم حالات الاستخدام."),
                    ("مريح", "مساحة أكبر بين العناصر."),
                    ("مضغوط", "تباعد أدنى للتخطيطات الكثيفة."),
                ],
            };
            spacing(["r1-rtl", "r2-rtl", "r3-rtl"], labels)
                .default_value(change.get())
                .on_change(move |value| {
                    if let Some(option) = SPACING.into_iter().find(|&option| value == option) {
                        change.set(option);
                    }
                })
        },
        move |query| query_with_spacing(query, selected.get()),
    )
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-radio-group-rows.json"))
        .sample("demo", demo())
        .sample("description", description())
        .sample("choice-card", choice_card())
        .sample("fieldset", fieldset())
        .sample("disabled", disabled())
        .sample("invalid", invalid())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::{tree_access_semantics, AccessRole};
    #[test]
    fn seven_independent_groups_and_one_selection_each() {
        let app = Mikui::new().child(examples());
        let tree = app.tree();
        let mut totals = (0, 0, 0);
        for node in tree.nodes() {
            match tree_access_semantics(tree, node).role {
                AccessRole::RadioGroup => totals.0 += 1,
                AccessRole::Radio(checked) => {
                    totals.1 += 1;
                    totals.2 += i32::from(checked);
                }
                _ => {}
            }
        }
        assert_eq!(totals, (7, 21, 7));
        let query = query_with_spacing("?lang=ar&spacing=compact&theme=dark", "default");
        assert_eq!(query, "?lang=ar&theme=dark&spacing=default");
        assert_eq!(saved_spacing(&query), "default");
        assert_eq!(saved_spacing("?spacing=bogus"), "comfortable");
    }
}
