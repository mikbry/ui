//! The seven Switch examples, composed as the pinned reference composes them.
//! A `Field` puts a Switch after its text, so a row with the Switch first is a
//! `View` with a `Label` for it.
use std::{cell::Cell, rc::Rc};

use mikui_core::components::{
    Field, FieldGroup, FieldOrientation, FieldWidth, Label, Switch, SwitchSize, View,
};

use super::{viewer_rows::Rows, viewer_rtl::localized_with_query};

/// The reference's `FieldLabel`, outside a `Field`.
const FIELD_LABEL: &str = "text-sm leading-snug font-medium text-foreground";

fn row(label: &str, description: &str, switch: Switch) -> Field {
    Field::new(label, switch)
        .description(description)
        .orientation(FieldOrientation::Horizontal)
        .width(FieldWidth::Sm)
}

/// A Switch and its text after it. The name is also set on the Switch, as a
/// sibling `Label` gives none on Graphics.
fn switch_first(switch: Switch, id: &str, text: &str, label: Label) -> View {
    View::new()
        .class("flex items-center gap-2")
        .child(switch.id(id).aria_label(text))
        .child(label.for_id(id))
}

const SHARE: &str = "Share across devices";
const FOCUS: &str = "Focus is shared across devices, and turns off when you leave the app.";

fn demo() -> View {
    let text = "Airplane Mode";
    let label = Label::new(text).standalone();
    switch_first(Switch::new(), "airplane-mode", text, label)
}

fn description() -> Field {
    row(SHARE, FOCUS, Switch::new().id("switch-focus-mode"))
}

fn choice_card() -> FieldGroup {
    FieldGroup::new()
        .width(FieldWidth::Sm)
        .child(row(SHARE, FOCUS, Switch::new().id("switch-share")).choice_card())
        .child(
            row(
                "Enable notifications",
                "Receive notifications when focus mode is enabled or disabled.",
                Switch::new().id("switch-notifications").checked(true),
            )
            .choice_card(),
        )
}

fn disabled() -> View {
    let text = "Disabled";
    let label = Label::new(text).class(FIELD_LABEL).disabled(true);
    let switch = Switch::new().disabled(true);
    switch_first(switch, "switch-disabled-unchecked", text, label)
}

fn invalid() -> Field {
    row(
        "Accept terms and conditions",
        "You must accept the terms and conditions to continue.",
        Switch::new().id("switch-terms"),
    )
    .invalid(true)
}

fn sizes() -> View {
    let sized = |size, id: &str, text: &str| {
        // The reference's text takes the rest of the row.
        let label = Label::new(text).class(format!("{FIELD_LABEL} flex-1"));
        switch_first(Switch::new().size(size), id, text, label)
    };
    View::new()
        .class("flex flex-col w-full max-w-40 gap-5")
        .child(sized(SwitchSize::Sm, "switch-size-sm", "Small"))
        .child(sized(SwitchSize::Default, "switch-size-default", "Default"))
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
            View::new()
                .class("w-full flex flex-col items-center")
                .child(row(
                    label,
                    description,
                    Switch::new()
                        .id("switch-focus-mode-rtl")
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
    fn nine_switches_have_the_references_ids_and_states() {
        let app = Mikui::new().child(examples());
        let found: Vec<_> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props } if type_name == "toggle" => Some((
                    props["id"].as_str()?.to_owned(),
                    props["checked"].as_bool()?,
                    mikui_runtime::tree_access_semantics(app.tree(), node).name?,
                )),
                _ => None,
            })
            .collect();
        let ids: Vec<_> = found.iter().map(|(id, ..)| id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "airplane-mode",
                "switch-focus-mode",
                "switch-share",
                "switch-notifications",
                "switch-disabled-unchecked",
                "switch-terms",
                "switch-size-sm",
                "switch-size-default",
                "switch-focus-mode-rtl",
            ]
        );
        let checked: Vec<_> = found.iter().filter(|s| s.1).map(|s| s.0.as_str()).collect();
        assert_eq!(checked, ["switch-notifications"]);
    }

    #[test]
    fn the_language_change_query_keeps_the_state() {
        let query = query_with_state("?component=switch&switch-checked=false", true);
        assert_eq!(query, "?component=switch&switch-checked=true");
        assert!(saved_state(&query));
        assert!(!saved_state("?component=switch"));
    }
}
