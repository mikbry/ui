use super::*;
use mikui_core::components::Mikui as CoreMikui;
use mikui_runtime::{AppTree, ButtonVariant, TextVariant};

fn fixture() -> (Rc<RefCell<WgpuApp>>, Rc<RefCell<CoreMikui>>, NodeId) {
    let mut tree = AppTree::new();
    let action = tree.actions_mut().register_local(|_| {});
    let id = tree
        .push_button(
            tree.root(),
            "Before",
            ButtonVariant::Primary,
            "w-40 mt-4",
            Some(action),
        )
        .unwrap();
    let mut app = WgpuApp::with_app_tree(
        CoreMikui::with_tree(tree),
        WgpuRendererRegistry::with_defaults(),
    );
    app.set_surface_size(400, 240, 1.0);
    let core = app.core().unwrap().clone();
    (Rc::new(RefCell::new(app)), core, id)
}

#[test]
fn owner_update_invalidates_before_change_and_captures_final_hover_pass() {
    let (app, core, id) = fixture();
    // The first pass discovers hover; the capture must accompany the second
    // pass's scene and options, with no second standalone layout.
    app.borrow_mut().pointer.update_cursor_raw(20.0, 25.0);
    let invalidated = Cell::new(false);
    let (value, snapshot) = WgpuApp::update_owner_frame(
        &app,
        || {
            assert!(app.try_borrow_mut().is_ok());
            assert!(core.try_borrow_mut().is_ok());
            invalidated.set(true);
        },
        || {
            assert!(invalidated.get());
            core.borrow_mut().tree_mut().set_button_label(id, "After");
            42
        },
    );
    assert_eq!(value, 42);
    let snapshot = snapshot.unwrap();
    let app = app.borrow();
    assert_eq!(app.hovered_node, Some(id));
    let hit = app.hit_tests.iter().find(|h| h.node == id).unwrap();
    let bounds = snapshot.layout.get(id).unwrap();
    assert_eq!(snapshot.frames.get(id).unwrap(), hit.rect);
    assert_eq!(hit.rect.origin.x, bounds.origin.x);
    assert_eq!(hit.rect.origin.y, bounds.origin.y);
    assert!(app
        .scene
        .primitives
        .iter()
        .any(|p| matches!(p, crate::types::Primitive::Text(t) if t.content == "After")));
    assert!(!core.borrow().tree().is_dirty());
}

#[test]
fn owner_flush_captures_clean_cached_frame_and_eager_scroll_resize_and_focus() {
    let (app, core, id) = fixture();
    let scroll = {
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let scroll = tree.push_scroll_area(tree.root(), "h-32 w-64").unwrap();
        for n in 0..12 {
            tree.push_text(scroll, format!("Row {n}"), TextVariant::Body, "h-8")
                .unwrap();
        }
        scroll
    };
    let (_, first) = WgpuApp::update_owner_frame(&app, || {}, || {});
    assert!(!app.borrow_mut().update_frame());
    // No dirty/epoch bump is needed for an identical explicit flush.
    let epoch = core.borrow().tree().epoch();
    let (_, repeated) = WgpuApp::update_owner_frame(&app, || {}, || {});
    assert_eq!(epoch, core.borrow().tree().epoch());
    assert_eq!(
        first.unwrap().layout.get(id),
        repeated.unwrap().layout.get(id)
    );
    let (_, snapshot) = WgpuApp::update_owner_frame(
        &app,
        || {},
        || {
            let mut app = app.borrow_mut();
            app.set_focused_node(Some(id));
            assert!(app.scroll_area_by(scroll, 32.0)); // eagerly rebuilds
            app.set_surface_size(600, 360, 1.5);
        },
    );
    let snapshot = snapshot.unwrap();
    assert_eq!(snapshot.focused_node, Some(id));
    assert_eq!(snapshot.frames.viewport(), app.borrow().scene.viewport);
    assert_eq!(app.borrow().scroll_offsets[&scroll], 32.0);
    let row = core.borrow().tree().get(scroll).unwrap().children[2];
    let bounds = snapshot.layout.get(row).unwrap();
    let layout = app
        .borrow()
        .layouts
        .iter()
        .find(|l| l.node == row)
        .unwrap()
        .rect;
    assert_eq!(bounds.origin.y, layout.origin.y);
    assert!(!app.borrow_mut().update_frame());
}

#[test]
fn failure_keeps_publication_absent_and_tree_dirty_then_retries() {
    use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
    struct Fails;
    impl WgpuRenderable for Fails {
        fn type_name(&self) -> &str {
            "owner_failure"
        }
        fn render(
            &self,
            _: &mikui_runtime::Node,
            _: &serde_json::Value,
            _: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
            Err(mikui_core::error::MikuiError::rendering("owner failure"))
        }
    }
    let (app, core, _) = fixture();
    WgpuApp::update_owner_frame(&app, || {}, || {});
    app.borrow_mut().registry.as_mut().unwrap().register(Fails);
    let mut failed = None;
    let (_, snapshot) = WgpuApp::update_owner_frame(
        &app,
        || {},
        || {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            failed = Some(
                tree.push_custom(tree.root(), "owner_failure", serde_json::Value::Null, "")
                    .unwrap(),
            );
        },
    );
    assert!(snapshot.is_none());
    assert!(core.borrow().tree().is_dirty());
    let (_, retry) = WgpuApp::update_owner_frame(
        &app,
        || {},
        || {
            core.borrow_mut().tree_mut().remove_node(failed.unwrap());
        },
    );
    assert!(retry.is_some());
    assert!(!app.borrow_mut().update_frame());
}

#[test]
fn mutation_unwind_leaves_invalidated_and_does_not_flush() {
    let (app, core, id) = fixture();
    let invalidated = Cell::new(false);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        WgpuApp::update_owner_frame(
            &app,
            || invalidated.set(true),
            || {
                assert!(invalidated.get());
                core.borrow_mut().tree_mut().set_button_label(id, "Pending");
                panic!("owner change failed");
            },
        );
    }));
    assert!(result.is_err());
    assert!(invalidated.get());
    assert!(core.borrow().tree().is_dirty());
    assert!(app.borrow_mut().update_frame());
    let scene = Rc::new(RefCell::new(WgpuApp::new(Scene::new(Size::new(
        400.0, 240.0,
    )))));
    assert!(WgpuApp::update_owner_frame(&scene, || {}, || {})
        .1
        .is_none());
}

#[test]
fn capture_follows_collection_reconciliation_and_warm_replay() {
    use mikui_core::components::{Button, ScrollArea};
    use std::num::NonZeroU32;
    let built = Rc::new(Cell::new(0));
    let count = built.clone();
    let core = CoreMikui::new().child(
        ScrollArea::windowed(100, NonZeroU32::new(40).unwrap(), move |index| {
            count.set(count.get() + 1);
            Button::new(format!("Row {index}")).on_press(|| {})
        })
        .class("w-80 h-24"),
    );
    let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    )));
    let core = app.borrow().core().unwrap().clone();
    let area = {
        let core = core.borrow();
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    let (_, first) = WgpuApp::update_owner_frame(&app, || {}, || {});
    let first = first.unwrap();
    let mounted = core.borrow().tree().mounted_windowed_rows(area).to_vec();
    assert!(!mounted.is_empty());
    for &(_, row) in &mounted {
        assert!(first.layout.get(row).is_some());
    }
    let built_before = built.get();
    let scene = app.borrow().scene().clone();
    let (_, warm) = WgpuApp::update_owner_frame(&app, || {}, || {});
    assert_eq!(built.get(), built_before);
    assert_eq!(*app.borrow().scene(), scene);
    for &(_, row) in &mounted {
        assert_eq!(
            first.layout.get(row),
            warm.as_ref().unwrap().layout.get(row)
        );
    }
    let button = core.borrow().tree().get(mounted[1].1).unwrap().children[0];
    let space = KeyCode::Space.into();
    let (_, shrunk) = WgpuApp::update_owner_frame(
        &app,
        || {},
        || {
            let mut app = app.borrow_mut();
            assert!(app.focus_node(button));
            assert!(app.handle_activation_key(space, " ", true, false));
            core.borrow_mut().tree_mut().set_windowed_count(area, 1);
        },
    );
    let shrunk = shrunk.unwrap();
    assert_eq!(shrunk.focused_node, None);
    assert_eq!(app.borrow().focused_node(), None);
    assert_eq!(app.borrow().armed_node, None);
    assert!(!core.borrow().tree().is_dirty());
    assert!(!app
        .borrow_mut()
        .handle_activation_key(space, " ", false, false));
    for &(_, row) in &mounted[1..] {
        assert!(core.borrow().tree().get(row).is_none());
        assert!(shrunk.layout.get(row).is_none());
        assert!(shrunk.frames.get(row).is_err());
    }
    assert!(
        first.layout.get(mounted[1].1).is_some(),
        "earlier capture stays owned"
    );
}
