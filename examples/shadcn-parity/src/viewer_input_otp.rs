//! Shared compositions for the pinned Base UI Input OTP examples.

use mikui_core::components::{
    field::FieldWidth, Button, ButtonIconPosition, ButtonSize, Card, CardContent, CardFooter,
    FieldGroup, Icon, IconLabel, InputOtp, Label, View,
};
use mikui_core::headless::{ButtonVariant, InputOtpPattern};

use super::{
    viewer_button::with_icon, viewer_empty_icons::REFRESH, viewer_icons::document,
    viewer_rows::Rows, viewer_rtl::localized,
};

const MINUS: &str = r#"<path d="M5 12h14"/>"#;

fn otp(length: usize, id: &str, name: &str) -> InputOtp {
    InputOtp::new(length)
        .display_slots()
        .pattern(InputOtpPattern::Any)
        .id(id)
        .accessible_name(name)
}

fn grouped_otp(id: &str, name: &str, width: usize) -> InputOtp {
    otp(6, id, name)
        .grouped(width)
        .separator(Icon::from_document(document(MINUS), IconLabel::Decorative))
}

fn otp_label(id: &str, name: &str) -> Label {
    Label::new(name).for_id(id)
}

fn demo() -> InputOtp {
    otp(6, "input-otp-demo", "One-time password").value("123456")
}

fn pattern() -> FieldGroup {
    let id = "digits-only";
    let label = "Digits Only";
    FieldGroup::new()
        .compact()
        .content(otp_label(id, label))
        .content(otp(6, id, label).pattern(InputOtpPattern::Digits))
}

fn separator() -> InputOtp {
    grouped_otp("input-otp-separator", "One-time password", 2)
}

fn disabled() -> InputOtp {
    grouped_otp("disabled", "One-time password", 3)
        .value("123456")
        .disabled(true)
}

fn controlled() -> InputOtp {
    otp(6, "input-otp-controlled", "One-time password")
        .with_feedback("Enter your one-time password.", "You entered: ")
}

fn invalid() -> InputOtp {
    grouped_otp("input-otp-invalid", "One-time password", 2)
        .value("000000")
        .invalid(true)
}

fn four_digits() -> InputOtp {
    otp(4, "input-otp-four-digits", "One-time password").pattern(InputOtpPattern::Digits)
}

fn alphanumeric() -> InputOtp {
    grouped_otp("input-otp-alphanumeric", "One-time password", 3)
        .pattern(InputOtpPattern::Alphanumeric)
}

fn form() -> FieldGroup {
    let id = "otp-verification";
    let label = "Verification code";
    let resend = with_icon(
        Button::new("Resend Code")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Xs),
        ButtonIconPosition::Start,
        REFRESH,
    )
    .keep_text_padding();
    FieldGroup::new().width(FieldWidth::Md).content(
        Card::new()
            .header(
                "Verify your login",
                "Enter the verification code we sent to your email address: m@example.com.",
            )
            .content(
                CardContent::new().child(
                    FieldGroup::new()
                        .class("gap-2")
                        .group(
                            FieldGroup::new()
                                .between()
                                .content(otp_label(id, label))
                                .content(resend),
                        )
                        .content(grouped_otp(id, label, 3).large(true).required(true))
                        .description_link(
                            "",
                            "I no longer have access to this email address.",
                            "#",
                        ),
                ),
            )
            .footer(
                CardFooter::new().child(
                    FieldGroup::new()
                        .class("gap-2")
                        .width(FieldWidth::Md)
                        .content(
                            Button::new("Verify")
                                .size(ButtonSize::Default)
                                .full_width(true)
                                .submit(),
                        )
                        .description_link("Having trouble signing in?", "Contact support", "#"),
                ),
            ),
    )
}

fn rtl() -> View {
    localized(|language| {
        let label = match language {
            "en" => "Verification code",
            "he" => "קוד אימות",
            _ => "رمز التحقق",
        };
        let id = "input-otp-rtl";
        View::new().child(
            FieldGroup::new()
                .compact()
                .width(FieldWidth::Xs)
                .content(otp_label(id, label))
                .content(otp(6, id, label).value("123456").rtl(language != "en")),
        )
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-input-otp-rows.json"))
        .sample("demo", demo())
        .sample("pattern", pattern())
        .sample("separator", separator())
        .sample("disabled", disabled())
        .sample("controlled", controlled())
        .sample("invalid", invalid())
        .sample("four-digits", four_digits())
        .sample("alphanumeric", alphanumeric())
        .sample("form", form())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn shared_input_otp_examples_mount_native_editors_and_slots() {
    use mikui_core::components::{view_input::EditorProjection, Mikui};
    use mikui_runtime::{view_geometry::ElementAttributes, NodeKind};

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    assert_eq!(
        tree.nodes()
            .filter(|node| tree
                .presentation::<ElementAttributes>(node.id)
                .is_some_and(|attrs| attrs
                    .0
                    .iter()
                    .any(|(name, value)| *name == "data-slot" && value == "input-otp-slot")))
            .count(),
        58,
    );
    let editors = tree
        .nodes()
        .filter_map(|node| {
            let NodeKind::TextField(field) = &node.kind else {
                return None;
            };
            let projection = tree.binding::<EditorProjection>(node.id)?;
            Some((field.id.as_deref().unwrap(), field, projection))
        })
        .collect::<Vec<_>>();
    assert_eq!(editors.len(), 10);
    for (id, field, projection) in editors {
        assert_eq!(
            projection.labels.len(),
            if id == "input-otp-four-digits" { 4 } else { 6 },
            "{id}",
        );
        assert_eq!(field.disabled, id == "disabled", "{id}");
        assert_eq!(field.invalid, id == "input-otp-invalid", "{id}");
        assert_eq!(field.required, id == "otp-verification", "{id}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;

    #[test]
    fn the_form_has_the_pages_field_gaps() {
        let app = Mikui::new().child(form());
        // Both of the page's `Field`s in the card are `gap-2`.
        let gaps: Vec<_> = app
            .tree()
            .nodes()
            .filter(|node| node.resolved.flex_column && node.children.len() > 1)
            .filter_map(|node| node.resolved.gap)
            .filter(|&gap| gap == 2 || gap == 3)
            .collect();
        assert_eq!(gaps, [2, 2]);
    }
}
