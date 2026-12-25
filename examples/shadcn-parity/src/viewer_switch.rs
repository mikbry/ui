//! The seven Switch examples. `Toggle` is the shared switch and `Field` names
//! it. There is no switch size or switch choice card.
use std::{cell::Cell, rc::Rc};

use mikui_core::components::{Field, FieldGroup, FieldOrientation, Toggle, View};

use super::{viewer_rows::Rows, viewer_rtl::localized_with_query};

fn row(label: &str, description: &str, toggle: Toggle) -> Field {
    Field::new(label, toggle)
        .description(description)
        .orientation(FieldOrientation::Horizontal)
}

fn column() -> View {
    View::new().class("flex flex-col w-full max-w-sm")
}

const SHARE: &str = "Share across devices";
const FOCUS: &str = "Focus is shared across devices, and turns off when you leave the app.";

fn demo() -> Toggle {
    Toggle::new().label("Airplane Mode")
}

fn description() -> View {
    column().child(row(SHARE, FOCUS, Toggle::new()))
}

/// `Field::checkbox_card` applies to a Checkbox only, so these are plain rows.
fn choice_card() -> View {
    View::new().class("w-full max-w-sm").child(
        FieldGroup::new()
            .child(row(SHARE, FOCUS, Toggle::new()))
            .child(row(
                "Enable notifications",
                "Receive notifications when focus mode is enabled or disabled.",
                Toggle::new().checked(true),
            )),
    )
}

fn disabled() -> Toggle {
    Toggle::new().label("Disabled").disabled(true)
}

fn invalid() -> View {
    column().child(
        row(
            "Accept terms and conditions",
            "You must accept the terms and conditions to continue.",
            Toggle::new(),
        )
        .invalid(true),
    )
}

/// `Toggle` has one size.
fn sizes() -> View {
    View::new()
        .class("flex flex-col w-full max-w-40 gap-5")
        .child(Toggle::new().label("Small"))
        .child(Toggle::new().label("Default"))
}

const STATE_PARAM: &str = "switch-checked";

fn saved_state(query: &str) -> bool {
    query
        .trim_start_matches('?')
        .split('&')
        .any(|pair| pair == "switch-checked=true")
}

fn query_with_state(query: &str, checked: bool) -> String {
    let mut params: Vec<_> = query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty() && pair.split('=').next() != Some(STATE_PARAM))
        .collect();
    let state = format!("{STATE_PARAM}={checked}");
    params.push(&state);
    format!("?{}", params.join("&"))
}

/// A language change remounts the pane, so the query keeps the checked state.
fn rtl() -> View {
    #[cfg(target_arch = "wasm32")]
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    #[cfg(not(target_arch = "wasm32"))]
    let query = String::new();
    let checked = Rc::new(Cell::new(saved_state(&query)));
    let change = Rc::clone(&checked);
    localized_with_query(
        move |language| {
            let [label, description] = match language {
                "en" => [SHARE, FOCUS],
                "he" => [
                    "שיתוף בין מכשירים",
                    "המיקוד משותף בין מכשירים, וכבה כשאתה עוזב את האפליקציה.",
                ],
                _ => [
                    "المشاركة عبر الأجهزة",
                    "يتم مشاركة التركيز عبر الأجهزة، ويتم إيقاف تشغيله عند مغادرة التطبيق.",
                ],
            };
            column().child(row(
                label,
                description,
                Toggle::new()
                    .checked(change.get())
                    .on_change(move |value| change.set(value)),
            ))
        },
        move |query| query_with_state(query, checked.get()),
    )
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-switch-rows.json"))
        .sample("demo", demo())
        .sample("description", description())
        .sample("choice-card", choice_card())
        .sample("disabled", disabled())
        .sample("invalid", invalid())
        .sample("sizes", sizes())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn nine_switches_start_on_the_pinned_states() {
        let app = Mikui::new().child(examples());
        let states: Vec<_> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props } if type_name == "toggle" => {
                    props["checked"].as_bool()
                }
                _ => None,
            })
            .collect();
        assert_eq!(states.len(), 9);
        assert_eq!(states.iter().filter(|&&checked| checked).count(), 1);
    }

    #[test]
    fn the_language_change_query_keeps_the_state() {
        let query = query_with_state("?component=switch&switch-checked=false", true);
        assert_eq!(query, "?component=switch&switch-checked=true");
        assert!(saved_state(&query));
        assert!(!saved_state("?component=switch"));
    }
}
