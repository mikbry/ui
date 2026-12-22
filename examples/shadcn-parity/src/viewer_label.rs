//! Shared compositions for the pinned Base UI Label examples.

use mikui_core::components::{Checkbox, FieldGroup, Label, View};

use super::{viewer_field, viewer_rows::Rows, viewer_rtl::localized};

fn terms(id: &str, text: &str) -> FieldGroup {
    FieldGroup::new()
        .horizontal()
        .content(Checkbox::new().id(id))
        .content(Label::new(text).for_id(id).standalone())
}

fn demo() -> FieldGroup {
    terms("terms", "Accept terms and conditions")
}

fn field() -> FieldGroup {
    viewer_field::demo()
}

fn rtl() -> View {
    localized(|language| {
        let text = match language {
            "en" => "Accept terms and conditions",
            "he" => "קבל תנאים והגבלות",
            _ => "قبول الشروط والأحكام",
        };
        View::new().child(terms("terms-rtl", text))
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-label-rows.json"))
        .sample("demo", demo())
        .sample("field", field())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn shared_label_examples_associate_standalone_and_field_captions() {
    use mikui_core::components::{label::associated_control, Mikui};
    use mikui_runtime::NodeKind;

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    for wanted in ["terms", "terms-rtl", "checkout-7j9-card-name-43j"] {
        let label = tree
            .nodes()
            .find(|node| {
                matches!(
                    &node.kind, NodeKind::Text(text) if text.for_id.as_deref() == Some(wanted)
                )
            })
            .expect("pinned label");
        let id = associated_control(tree, label.id).expect("associated control");
        match &tree.get(id).unwrap().kind {
            NodeKind::TextField(input) => assert_eq!(input.id.as_deref(), Some(wanted)),
            NodeKind::Custom { type_name, props } => {
                assert_eq!(type_name, "checkbox");
                assert_eq!(props["id"].as_str(), Some(wanted));
            }
            _ => panic!("expected a form control"),
        }
    }
}
