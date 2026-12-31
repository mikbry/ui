use super::*;
use crate::WgpuRendererRegistry;
use mikui_core::components::{Mikui, TabItem, Tabs, Text};

#[test]
fn appkit_gets_a_tab_list_and_tabs_that_keep_focus_while_disabled() {
    let tabs = Tabs::new()
        .item(TabItem::new("Account").content(Text::new("Your account")))
        .item(
            TabItem::new("Billing")
                .content(Text::new("Your bills"))
                .disabled(true),
        )
        .item(TabItem::new("Team").content(Text::new("Your team")));
    let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
        Mikui::new().child(tabs),
        WgpuRendererRegistry::with_defaults(),
    )));
    let read = || {
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        plan(&app.borrow(), None, walk.unwrap()).unwrap()
    };
    let initial = read();
    let named = |plan: &Plan, name: &str| {
        let found = plan
            .nodes
            .iter()
            .find(|node| node.name.as_deref() == Some(name));
        found.unwrap().clone()
    };
    let value = |plan: &Plan, name| plan.values.get(&named(plan, name).id).cloned();
    assert!(initial
        .values
        .values()
        .any(|value| *value == AccessibilityValue::TabList));
    for (name, selected) in [("Account", true), ("Billing", false), ("Team", false)] {
        assert_eq!(
            value(&initial, name),
            Some(AccessibilityValue::Tab { selected })
        );
    }
    assert!(mikui_native::appkit::accessibility_tree_is_publishable(
        &initial.nodes,
        &initial.values
    ));

    let request = |plan: &Plan, name, action| {
        plan.published
            .resolve_action(&app.borrow(), named(plan, name).id, action)
    };
    let billing = named(&initial, "Billing");
    assert!(!billing.enabled && billing.focusable && !billing.pressable);
    assert!(request(&initial, "Billing", AccessibilityAction::Press).is_none());
    assert!(request(&initial, "Billing", AccessibilityAction::Focus).is_some());
    let press = request(&initial, "Team", AccessibilityAction::Press);
    assert!(super::super::native_routes::dispatch_action(&app, press));
    assert_eq!(
        value(&read(), "Team"),
        Some(AccessibilityValue::Tab { selected: true })
    );
}
