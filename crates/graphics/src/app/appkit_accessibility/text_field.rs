//! Only the built-in editors have a reviewed committed value.
//! Custom role hints and transient marked text must never supply AXValue,
//! and a password supplies only its length.

use super::AccessibilityValue;
use mikui_core::text_access::{editor_state, ShownText};
use mikui_runtime::{AppTree, NodeId, NodeKind};

/// The value of a `TextField` or textarea. What an input method composes is
/// not part of it. `None` for anything else.
pub(super) fn committed_value(tree: &AppTree, id: NodeId) -> Option<AccessibilityValue> {
    let Some(state) = editor_state(tree, id) else {
        // A file input, whose picker owns it.
        return match &tree.get(id)?.kind {
            NodeKind::TextField(field) => Some(AccessibilityValue::TextField(field.value.clone())),
            _ => None,
        };
    };
    Some(match state.value {
        ShownText::Password { characters } => AccessibilityValue::SecureTextField { characters },
        ShownText::Text(text) if state.multiline => AccessibilityValue::TextArea(text),
        ShownText::Text(text) => AccessibilityValue::TextField(text),
    })
}

#[cfg(test)]
#[path = "password_tests.rs"]
mod password_tests;

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::app::native_routes::is_focus_control;
    use crate::WgpuRendererRegistry;
    use mikui_core::components::Mikui;

    #[test]
    fn custom_password_editor_cannot_opt_into_plain_text_projection() {
        use crate::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};

        struct Password;
        impl WgpuRenderable for Password {
            fn type_name(&self) -> &str {
                "password"
            }

            fn render(
                &self,
                _: &mikui_runtime::Node,
                _: &serde_json::Value,
                _: &mut WgpuRenderCtx<'_>,
            ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
                Ok(WgpuRenderOutcome::ChildrenHandled)
            }
        }

        let mut registry = WgpuRendererRegistry::with_defaults();
        registry.register(Password);
        let mut tree = AppTree::new();
        let editor = tree
            .push_custom(
                tree.root(),
                "password",
                serde_json::json!({
                    "value": "private",
                    "a11y": { "role": "text_field", "name": "Password", "focusable": true }
                }),
                "w-40 h-12",
            )
            .unwrap();
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            registry,
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let walk = walk.unwrap();
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        let access = crate::app::overlay_accessibility::tree(&app, core.tree(), &walk);
        assert_eq!(access.get(editor).unwrap().role, AccessRole::TextField);
        assert!(!is_focus_control(core.tree(), &walk, editor));
        let candidate = plan(&app, None, walk).unwrap();
        assert!(candidate.nodes.is_empty());
        assert!(candidate.values.is_empty());
    }

    #[test]
    fn ax_focus_repairs_a_matching_keyboard_stop_after_host_blur() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "Jo", "Name", "w-40 h-12", false, false, None)
            .unwrap();
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        )));
        let core = app.borrow().core().unwrap().clone();
        WgpuApp::update_owner_frame(&app, || {}, || {});
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                assert!(app.borrow_mut().focus_node(field));
                assert!(core.borrow_mut().tree_mut().blur_text_field());
                assert_eq!(app.borrow().focused_node(), Some(field));
                assert!(dispatch_action(&app, Some(Dispatch::Focus(field))));
                assert_eq!(core.borrow().tree().focused_text_field(), Some(field));
            },
        );
        let focused = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let id = focused.nodes[0].id;
        assert_eq!(focused.focus, Some(id));
        assert_eq!(app.borrow().text_field_ime_target().unwrap().0, field);

        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                assert!(core.borrow_mut().tree_mut().blur_text_field());
            },
        );
        let blurred = plan(&app.borrow(), Some(&focused.published), walk.unwrap()).unwrap();
        assert_eq!(blurred.focus, None);
        assert_eq!(blurred.values, focused.values);
        assert_eq!(app.borrow().text_field_ime_target(), None);
        let action =
            blurred
                .published
                .resolve_action(&app.borrow(), id, AccessibilityAction::Focus);
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                assert!(dispatch_action(&app, action));
            },
        );
        let restored = plan(&app.borrow(), Some(&blurred.published), walk.unwrap()).unwrap();
        assert_eq!(restored.focus, Some(id));
        assert_eq!(core.borrow().tree().focused_text_field(), Some(field));
    }

    #[cfg(winit_shell)]
    #[test]
    fn ax_focus_activates_the_editor_for_keys_and_preserves_a_live_composition() {
        use mikui_core::platform::window_event::{Ime, KeyCode};
        use AccessibilityAction::{Focus, Press};

        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "abc", "Name", "w-40 h-12", false, false, None)
            .unwrap();
        tree.set_text_field_value(field, "abc", 2, Some(1));
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        )));
        let core = app.borrow().core().unwrap().clone();
        let frame = |previous: Option<&Plan>, change: &mut dyn FnMut()| {
            let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, change);
            plan(&app.borrow(), previous.map(|p| &p.published), walk.unwrap()).unwrap()
        };
        let initial = frame(None, &mut || {});
        let node = &initial.nodes[0];
        assert!(node.enabled && node.focusable && !node.pressable);
        assert_eq!(node.name.as_deref(), Some("Name"));
        assert_eq!(initial.focus, None);
        let id = node.id;
        let resolve =
            |plan: &Plan, action| plan.published.resolve_action(&app.borrow(), id, action);
        assert!(resolve(&initial, Press).is_none());
        let focus = |plan: &Plan| {
            let dispatch = resolve(plan, Focus);
            assert!(dispatch_action(&app, dispatch));
        };
        let focused = frame(Some(&initial), &mut || {
            focus(&initial);
            assert!(app.borrow().focus_ring_fade_anchor.is_some());
        });
        assert_eq!(focused.focus, Some(id));
        assert_eq!(app.borrow().focused_node, Some(field));
        assert_eq!(core.borrow().tree().focused_text_field(), Some(field));
        assert_eq!(app.borrow().text_field_ime_target().unwrap().0, field);
        let edited = frame(Some(&focused), &mut || {
            assert!(app
                .borrow_mut()
                .apply_focused_text_field_key(KeyCode::KeyE.into(), Some("é")));
        });
        assert_eq!(edited.nodes[0].id, id);
        assert_eq!(edited.nodes[0].name, node.name);
        assert_eq!(
            edited.values[&id],
            AccessibilityValue::TextField("aéc".into())
        );

        // Simulate the host acknowledging the new IME target. A redundant
        // AX request must leave its marked text and insertion point alone.
        let composing = frame(Some(&edited), &mut || {
            let mut app = app.borrow_mut();
            app.ime_target = Some(field);
            app.apply_text_field_ime(Ime::Enabled);
            assert!(app.apply_text_field_ime(Ime::Preedit("X".into(), None)));
        });
        let again = frame(Some(&composing), &mut || focus(&composing));
        assert!(app.borrow().preedit.is_some());
        assert_eq!(again.values, edited.values);
        assert_eq!(again.focus, Some(id));

        core.borrow_mut()
            .tree_mut()
            .set_text_field_state(field, "aéc", 3, None, "Name", true);
        assert!(resolve(&again, Focus).is_none());
        let disabled = frame(Some(&again), &mut || {});
        assert_eq!(disabled.nodes[0].id, id);
        assert!(!disabled.nodes[0].enabled && !disabled.nodes[0].focusable);
        assert_eq!(disabled.focus, None);
        assert!(resolve(&disabled, Focus).is_none());
        assert_eq!(core.borrow().tree().focused_text_field(), None);
        assert!(app.borrow().preedit.is_none());
        assert!(!app
            .borrow_mut()
            .apply_text_field_ime(Ime::Commit("late".into())));

        let enabled = frame(Some(&disabled), &mut || {
            core.borrow_mut()
                .tree_mut()
                .set_text_field_state(field, "aéc", 3, None, "Name", false);
        });
        assert_eq!(enabled.focus, None);
        assert!(resolve(&enabled, Focus).is_some());
        assert_eq!(core.borrow().tree().focused_text_field(), None);
        assert_eq!(enabled.values, edited.values);
    }

    #[test]
    fn windowed_scroll_preserves_live_preedit_and_retires_stale_focus_routes() {
        use crate::platform::Ime;
        use mikui_core::components::{ScrollArea, TextField};

        let core = Mikui::new().child(
            ScrollArea::windowed(80, std::num::NonZeroU32::new(40).unwrap(), |_| {
                TextField::new("Jo").placeholder("Name")
            })
            .class("w-80 h-24"),
        );
        let area = core.tree().get(core.tree().root()).unwrap().children[0];
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            core,
            WgpuRendererRegistry::with_defaults(),
        )));
        let core = app.borrow().core().unwrap().clone();
        WgpuApp::update_owner_frame(&app, || {}, || {});
        let field = {
            let core = core.borrow();
            let tree = core.tree();
            let row = tree.mounted_windowed_rows(area)[0].1;
            tree.get(row).unwrap().children[0]
        };
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                let mut app = app.borrow_mut();
                assert!(app.focus_node(field));
                app.ime_target = Some(field);
                app.apply_text_field_ime(Ime::Enabled);
                assert!(app.apply_text_field_ime(Ime::Preedit("仮".into(), None)));
            },
        );
        let focused = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let id = focused.focus.unwrap();
        assert_eq!(
            focused.values[&id],
            AccessibilityValue::TextField("Jo".into())
        );

        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                let mut app = app.borrow_mut();
                // The first row is clipped but still mounted in overscan.
                assert!(app.scroll_area_by(area, 48.0));
                assert_eq!(app.focused_node(), Some(field));
                assert!(app.preedit.is_some());
                assert_eq!(app.pending_ime_target, None);

                // Check the eager rebuild before the owner's capture can repair it.
                assert!(app.scroll_area_by(area, 800.0));
                assert_eq!(app.focused_node(), None);
                assert!(app.preedit.is_none());
                assert_eq!(app.pending_ime_target, Some(None));
                assert!(!app.apply_text_field_ime(Ime::Commit("late".into())));
            },
        );
        let retired = plan(&app.borrow(), Some(&focused.published), walk.unwrap()).unwrap();
        assert_eq!(retired.focus, None);
        assert!(!retired.values.contains_key(&id));
        for publication in [&focused.published, &retired.published] {
            assert!(publication
                .resolve_action(&app.borrow(), id, AccessibilityAction::Focus)
                .is_none());
        }
    }

    #[test]
    fn scroll_clip_limits_text_field_frames_and_focus_routes() {
        let mut tree = AppTree::new();
        let scroll = tree.push_scroll_area(tree.root(), "w-48 h-6").unwrap();
        for name in ["First", "Second"] {
            tree.push_text_field(scroll, "", name, "w-40 h-16 shrink-0", false, false, None)
                .unwrap();
        }
        let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        )));
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let first = plan(&app.borrow(), None, walk.unwrap()).unwrap();
        let [field] = first.nodes.as_slice() else {
            panic!("expected one visible editor, got {:?}", first.nodes)
        };
        assert_eq!(field.name.as_deref(), Some("First"));
        assert_eq!(field.parent, None);
        assert_eq!(
            field.bounds[3],
            f64::from(app.borrow().scroll_viewports[&scroll].rect.size.height)
        );
        let (_, walk) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || assert!(app.borrow_mut().scroll_area_by(scroll, 100.0)),
        );
        let second = plan(&app.borrow(), Some(&first.published), walk.unwrap()).unwrap();
        assert_eq!(second.nodes.len(), 1);
        assert_eq!(second.nodes[0].name.as_deref(), Some("Second"));
        assert!(second
            .published
            .resolve_action(&app.borrow(), field.id, AccessibilityAction::Focus)
            .is_none());
    }
}
