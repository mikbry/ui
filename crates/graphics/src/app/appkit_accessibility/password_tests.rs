//! What a built-in password field hands to AppKit, state by state (#1297).
use super::super::*;
use crate::WgpuRendererRegistry;
use mikui_core::components::Mikui;

fn editor_of(kind: mikui_core::components::TextFieldKind, text: &str) -> Rc<RefCell<WgpuApp>> {
    let core = Mikui::new().child(
        mikui_core::components::TextField::new(text)
            .accessible_name("Secret")
            .kind(kind)
            .class("w-40 h-12"),
    );
    Rc::new(RefCell::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    )))
}

/// Every state a user takes a password through: shown, focused, edited,
/// selected, cleared, typed again. Returns what each one publishes.
fn password_plans() -> Vec<(&'static str, String, Plan)> {
    use crate::platform::{KeyCode, PhysicalKey};

    let app = editor_of(mikui_core::components::TextFieldKind::Password, "privé");
    let core = app.borrow().core().unwrap().clone();
    let field = {
        let core = core.borrow();
        let tree = core.tree();
        tree.get(tree.root()).unwrap().children[0]
    };
    let key = |code, text: Option<&str>| {
        assert!(app
            .borrow_mut()
            .apply_focused_text_field_key(PhysicalKey::Code(code), text));
    };
    let steps: [(&'static str, &dyn Fn()); 6] = [
        ("shown", &|| {}),
        ("focused", &|| assert!(app.borrow_mut().focus_node(field))),
        ("edited", &|| key(KeyCode::KeyE, Some("x"))),
        ("selected", &|| {
            let end = "privéx".len();
            let mut core = core.borrow_mut();
            core.tree_mut()
                .set_text_field_value(field, "privéx", end, Some(0));
        }),
        ("cleared", &|| key(KeyCode::Backspace, None)),
        ("typed again", &|| {
            key(KeyCode::KeyE, Some("z"));
            key(KeyCode::KeyQ, Some("q"));
        }),
    ];
    let mut plans: Vec<(&'static str, String, Plan)> = Vec::new();
    for (step, change) in steps {
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, change);
        let previous = plans.last().map(|(_, _, plan)| &plan.published);
        let next = plan(&app.borrow(), previous, walk.unwrap()).unwrap();
        let core = core.borrow();
        let NodeKind::TextField(props) = &core.tree().get(field).unwrap().kind else {
            panic!("expected the password editor")
        };
        plans.push((step, props.value.clone(), next));
    }
    plans
}

#[test]
fn built_in_password_field_never_publishes_its_text() {
    let plans = password_plans();
    let typed: Vec<_> = plans.iter().map(|(_, text, _)| text.as_str()).collect();
    assert_eq!(typed, ["privé", "privé", "privéx", "privéx", "", "zq"]);
    for (step, text, plan) in &plans {
        let published = format!("{:?} {:?}", plan.nodes, plan.values);
        assert!(
            text.is_empty() || !published.contains(text.as_str()),
            "{step}: the typed text is in {published}"
        );
    }
}

#[test]
fn built_in_password_field_is_a_secure_text_field_through_edits() {
    let plans = password_plans();
    let id = plans[0].2.nodes[0].id;
    for (step, text, plan) in &plans {
        let [field] = plan.nodes.as_slice() else {
            panic!("{step}: expected one editor, got {:?}", plan.nodes)
        };
        assert_eq!(field.id, id, "{step}");
        assert_eq!(field.name.as_deref(), Some("Secret"), "{step}");
        assert!(field.enabled && field.focusable && !field.pressable);
        assert_eq!(
            plan.values[&id],
            AccessibilityValue::SecureTextField {
                characters: text.chars().count()
            },
            "{step}"
        );
    }
    assert_eq!(plans.last().unwrap().2.focus, Some(id));
}

#[test]
fn every_other_built_in_text_field_publishes_its_value() {
    use mikui_core::components::TextFieldKind::{Email, Search, Tel, Text, Time, Url};
    for kind in [Text, Search, Email, Url, Tel, Time] {
        let app = editor_of(kind, "privé");
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let plan = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        assert_eq!(
            plan.values[&plan.nodes[0].id],
            AccessibilityValue::TextField("privé".into()),
            "{kind:?}"
        );
    }
}
