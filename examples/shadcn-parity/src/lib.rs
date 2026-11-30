//! Browser fixture for issues #278 and #353 — a side-by-side comparison of
//! the production `mikui-web` DOM renderer against a pinned, hand-vendored
//! shadcn/ui reference (`index.html` + `shadcn.html`, see README.md).
//!
//! `card()`, `buttons()`, `inputs()`, and `scroll_area()` build the shared
//! `mikui-core` component tree used by both the host-side contract test
//! below (`cargo test --workspace`, no browser) and the
//! `#[wasm_bindgen(start)]` mount further down. Keeping the fixture as
//! plain functions over `mikui_core::prelude::Mikui` lets the host test
//! assert node kinds/variants/disabled flags without a wasm runtime, while
//! `start()` feeds the identical shape into `mikui_web::Mikui` to produce the
//! actual DOM `shadcn.html`'s hand-written markup is compared against.
#[cfg(any(test, target_arch = "wasm32"))]
use mikui_core::prelude::*;

/// Card: header (title + description), content, and a two-button footer —
/// the shadcn `Card`/`CardHeader`/`CardTitle`/`CardDescription`/
/// `CardContent`/`CardFooter` slots, mirrored in `shadcn.html`.
#[cfg(any(test, target_arch = "wasm32"))]
fn card() -> Card {
    Card::new()
        .class("parity-card")
        .child(
            View::new()
                .class("parity-card-header")
                .child(Text::new("Team members").class("parity-card-title"))
                .child(
                    Text::new("Invite teammates to collaborate.").class("parity-card-description"),
                ),
        )
        .child(Text::new("3 members · 2 pending invites").class("parity-card-content"))
        .child(
            View::new()
                .class("parity-card-footer")
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Outline)
                        .class("parity-btn"),
                )
                .child(
                    Button::new("Invite")
                        .variant(ButtonVariant::Primary)
                        .class("parity-btn"),
                ),
        )
}

/// Button row covering the four states #278 asks for: default, outline,
/// disabled, and a fourth button both `mikui.html` and `shadcn.html` give
/// programmatic keyboard focus on load so every screenshot already shows
/// the `:focus-visible` ring (see README.md's screenshot workflow).
#[cfg(any(test, target_arch = "wasm32"))]
fn buttons() -> View {
    View::new()
        .class("parity-button-row")
        .child(
            Button::new("Default")
                .variant(ButtonVariant::Primary)
                .class("parity-btn"),
        )
        .child(
            Button::new("Outline")
                .variant(ButtonVariant::Outline)
                .class("parity-btn"),
        )
        .child(
            Button::new("Disabled")
                .variant(ButtonVariant::Primary)
                .disabled(true)
                .class("parity-btn"),
        )
        .child(
            Button::new("Keyboard focus")
                .variant(ButtonVariant::Primary)
                .class("parity-btn parity-btn-focus-target"),
        )
}

/// Input row: the default/disabled/invalid matrix `examples/showcase-common`
/// already exercises for `TextField`, plus a fourth field both `mikui.html`
/// and `shadcn.html` give programmatic keyboard focus when loaded with
/// `?focus=input` — the #353 "focused" state, mirroring exactly how the
/// button row's fourth button already covers `?focus=button` (the default,
/// see `buttons()` above and README.md's screenshot workflow).
#[cfg(any(test, target_arch = "wasm32"))]
fn inputs() -> View {
    View::new()
        .class("parity-input-row")
        .child(
            TextField::new("")
                .placeholder("Email")
                .class("parity-input parity-input-default"),
        )
        .child(
            TextField::new("disabled@example.com")
                .disabled(true)
                .class("parity-input parity-input-disabled"),
        )
        .child(
            TextField::new("not-an-email")
                .placeholder("Email")
                .invalid(true)
                .class("parity-input parity-input-invalid"),
        )
        .child(
            TextField::new("")
                .placeholder("Keyboard focus")
                .class("parity-input parity-input-focus-target"),
        )
}

/// Scroll area: a fixed-height box holding ten rows, deliberately taller
/// than the box, so both panes must actually clip/scroll instead of
/// overflowing visibly — the #328 "bounded height" case #353 asks for.
/// `capture.mjs` passes Chrome `--hide-scrollbars`, so neither pane's
/// scrollbar paints in a screenshot either way; the in-page self-check
/// instead asserts `scrollHeight > clientHeight`, which is what actually
/// proves the box is bounded (see README.md's comparison table for the
/// scrollbar-chrome gap this leaves undocumented-by-screenshot).
#[cfg(any(test, target_arch = "wasm32"))]
fn scroll_area() -> ScrollArea {
    let mut area = ScrollArea::new().class("parity-scroll");
    for n in 1..=10 {
        area = area.child(Text::new(format!("Item {n:02}")).class("parity-scroll-item"));
    }
    area
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::{buttons, card, inputs, scroll_area};
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(start)]
    pub fn start() -> Result<(), JsValue> {
        let document = web_sys::window().unwrap().document().unwrap();
        let style = document.create_element("style")?;
        style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
        document.head().unwrap().append_child(&style)?;
        mikui_web::Mikui::new()?
            .child(card())
            .child(buttons())
            .child(inputs())
            .child(scroll_area())
            .run()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_runtime::NodeKind;

    fn fixture() -> Mikui {
        Mikui::new()
            .child(card())
            .child(buttons())
            .child(inputs())
            .child(scroll_area())
    }

    #[test]
    fn fixture_has_one_card_and_six_buttons() {
        let app = fixture();
        let mut cards = 0;
        let mut button_count = 0;
        for node in app.tree().nodes() {
            match &node.kind {
                NodeKind::Card(_) => cards += 1,
                NodeKind::Button(_) => button_count += 1,
                _ => {}
            }
        }
        assert_eq!(cards, 1, "exactly one Card node");
        assert_eq!(button_count, 6, "card footer (2) + button row (4)");
    }

    #[test]
    fn exactly_one_button_is_disabled() {
        let app = fixture();
        let disabled_count = app
            .tree()
            .nodes()
            .filter(|node| matches!(&node.kind, NodeKind::Button(b) if b.disabled))
            .count();
        assert_eq!(disabled_count, 1, "only the 'Disabled' button is disabled");
    }

    #[test]
    fn button_row_covers_default_outline_disabled_and_focus_states() {
        let app = fixture();
        let labels: Vec<(&str, ButtonVariant, bool)> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Button(b) => Some((b.label.as_str(), b.variant, b.disabled)),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&("Default", ButtonVariant::Primary, false)));
        assert!(labels.contains(&("Outline", ButtonVariant::Outline, false)));
        assert!(labels.contains(&("Disabled", ButtonVariant::Primary, true)));
        assert!(labels.contains(&("Keyboard focus", ButtonVariant::Primary, false)));
    }

    #[test]
    fn card_footer_has_an_outline_cancel_and_primary_invite_action() {
        let app = fixture();
        let labels: Vec<(&str, ButtonVariant)> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Button(b) => Some((b.label.as_str(), b.variant)),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&("Cancel", ButtonVariant::Outline)));
        assert!(labels.contains(&("Invite", ButtonVariant::Primary)));
    }

    #[test]
    fn fixture_has_four_text_fields_covering_default_disabled_invalid_and_focus() {
        let app = fixture();
        let fields: Vec<(&str, &str, bool, bool)> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::TextField(f) => Some((
                    f.value.as_str(),
                    f.placeholder.as_str(),
                    f.disabled,
                    f.invalid,
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            fields.len(),
            4,
            "default + disabled + invalid + focus-target text fields"
        );
        assert!(
            fields.contains(&("", "Email", false, false)),
            "default field is empty, enabled, and valid"
        );
        assert!(
            fields.contains(&("disabled@example.com", "", true, false)),
            "disabled field carries a value but is not invalid"
        );
        assert!(
            fields.contains(&("not-an-email", "Email", false, true)),
            "invalid field is enabled but flagged invalid"
        );
        assert!(
            fields.contains(&("", "Keyboard focus", false, false)),
            "focus-target field is empty, enabled, and valid"
        );
    }

    #[test]
    fn fixture_has_one_scroll_area_with_ten_rows() {
        let app = fixture();
        let scroll_areas = app
            .tree()
            .nodes()
            .filter(|node| matches!(&node.kind, NodeKind::ScrollArea(_)))
            .count();
        assert_eq!(scroll_areas, 1, "exactly one ScrollArea node");

        let rows = app
            .tree()
            .nodes()
            .filter(|node| node.class.raw().contains("parity-scroll-item"))
            .count();
        assert_eq!(rows, 10, "ten rows, taller than the bounded box");
    }
}
