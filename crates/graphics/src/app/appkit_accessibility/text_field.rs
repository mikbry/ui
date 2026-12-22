//! Only the built-in single-line editor has a reviewed committed value.
//! Custom role hints and transient marked text must never supply AXValue,
//! and a password supplies only its length.

use super::{AccessibilityValue, WalkSnapshot};
use mikui_runtime::{Node, NodeKind, TextFieldKind, TextFieldProps};

pub(super) fn focusable(node: &Node, walk: &WalkSnapshot) -> bool {
    matches!(&node.kind, NodeKind::TextField(field) if !field.disabled)
        && walk.frames.get(node.id).is_ok()
}

pub(super) fn committed_value(field: &TextFieldProps) -> AccessibilityValue {
    if field.kind == TextFieldKind::Password {
        AccessibilityValue::SecureTextField {
            characters: field.value.chars().count(),
        }
    } else {
        AccessibilityValue::TextField(field.value.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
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
        let access = compute_accessibility_subtree(core.tree(), &walk.layout, core.tree().root());
        assert_eq!(access.get(editor).unwrap().role, AccessRole::TextField);
        assert!(!is_focus_control(core.tree(), &walk, editor));
        let candidate = plan(&app, None, walk).unwrap();
        assert!(candidate.nodes.is_empty());
        assert!(candidate.values.is_empty());
    }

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
        use winit::{event::Ime, keyboard::KeyCode};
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
