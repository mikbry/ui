//! Same-walk geometry; no OS adapter or physical accessibility claim.
use mikui_graphics::types::{Point, Rect, Size};
use mikui_graphics::walker::frames::FrameError;
use mikui_graphics::walker::{walk_app_tree_with_snapshot, WalkOptions, WalkOutput, WalkSnapshot};
use mikui_graphics::{bridge::WgpuRendererRegistry, theme::WgpuTheme, BlendSpace};
use mikui_runtime::{AppTree, ButtonVariant, NodeId, TextVariant};
use mikui_text::BitmapTextSystem;
use std::collections::HashMap;

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
mod owner_focus {
    use super::*;
    use mikui_core::components::{Mikui, ScrollArea, TextField};
    use mikui_graphics::WgpuApp;
    use std::{cell::RefCell, rc::Rc};

    fn editor() -> (Rc<RefCell<WgpuApp>>, NodeId) {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "Jo", "Name", "w-40 h-10", false, false, None)
            .unwrap();
        let app = WgpuApp::with_app_tree(
            Mikui::with_tree(tree),
            WgpuRendererRegistry::with_defaults(),
        );
        (Rc::new(RefCell::new(app)), field)
    }

    fn frame(app: &Rc<RefCell<WgpuApp>>, change: impl FnOnce()) -> WalkSnapshot {
        let (_, walk) = WgpuApp::update_owner_frame(app, || {}, change);
        let walk = walk.unwrap();
        assert_eq!(walk.focused_node, app.borrow().focused_node());
        walk
    }

    #[test]
    fn host_focus_reaches_the_first_owner_walk() {
        let (app, field) = editor();
        let core = app.borrow().core().unwrap().clone();
        let walk = frame(&app, || {
            assert!(core.borrow_mut().tree_mut().focus_text_field(field));
        });
        assert_eq!(core.borrow().tree().focused_text_field(), Some(field));
        assert_eq!(walk.focused_node, Some(field));
        let retired = frame(&app, || {
            core.borrow_mut().tree_mut().remove_node(field).unwrap();
        });
        assert_eq!(retired.focused_node, None);
        assert_eq!(core.borrow().tree().focused_text_field(), None);
    }

    #[test]
    fn layout_retires_windowed_editor_focus_in_the_same_owner_walk() {
        let core = Mikui::new().child(
            ScrollArea::windowed(1, std::num::NonZeroU32::new(40).unwrap(), |_| {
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
        frame(&app, || {});
        let first_field = || {
            let core = core.borrow();
            let tree = core.tree();
            let row = tree.mounted_windowed_rows(area)[0].1;
            tree.get(row).unwrap().children[0]
        };
        let field = first_field();
        let focused = frame(&app, || {
            assert!(core.borrow_mut().tree_mut().focus_text_field(field));
        });
        assert_eq!(focused.focused_node, Some(field));
        assert!(focused.frames.get(field).is_ok());

        let retired = frame(&app, || {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            assert!(tree.set_windowed_count(area, 0));
            // The row is still live until this frame's layout runs.
            assert_eq!(tree.focused_text_field(), Some(field));
            assert!(tree.get(field).is_some());
        });
        assert!(core.borrow().tree().get(field).is_none());
        assert_eq!(core.borrow().tree().focused_text_field(), None);
        assert!(retired.layout.get(field).is_none());
        assert_eq!(retired.frames.get(field), Err(FrameError::MissingLayout));
        assert_eq!(retired.focused_node, None);

        let restored = frame(&app, || {
            assert!(core.borrow_mut().tree_mut().set_windowed_count(area, 1));
        });
        assert_ne!(first_field(), field);
        assert_eq!(restored.focused_node, None);
        assert_eq!(core.borrow().tree().focused_text_field(), None);
    }

    #[test]
    fn host_blur_clears_the_keyboard_focused_editor_in_the_same_walk() {
        let (app, field) = editor();
        let core = app.borrow().core().unwrap().clone();
        frame(&app, || {});
        let focused = frame(&app, || assert!(app.borrow_mut().focus_node(field)));
        assert_eq!(focused.focused_node, Some(field));
        let blurred = frame(&app, || {
            assert!(core.borrow_mut().tree_mut().blur_text_field())
        });
        assert_eq!(core.borrow().tree().focused_text_field(), None);
        assert_eq!(blurred.focused_node, None);
    }

    #[test]
    fn tab_continues_from_the_host_editor_and_keeps_button_focus() {
        let (app, field) = editor();
        let core = app.borrow().core().unwrap().clone();
        let button = {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let action = tree.actions_mut().register_local(|_| {});
            tree.push_button(
                tree.root(),
                "Next",
                ButtonVariant::Primary,
                "w-40 h-10",
                Some(action),
            )
            .unwrap()
        };
        frame(&app, || {});
        let tab = || frame(&app, || assert!(app.borrow_mut().apply_tab_press(false)));
        for _ in 0..2 {
            let focused = frame(&app, || {
                assert!(core.borrow_mut().tree_mut().focus_text_field(field));
            });
            assert_eq!(focused.focused_node, Some(field));
            assert_eq!(tab().focused_node, Some(button));
            assert_eq!(core.borrow().tree().focused_text_field(), None);
        }
    }
}

fn walk(tree: &AppTree, offsets: &HashMap<NodeId, f32>) -> (WalkOutput, WalkSnapshot) {
    walk_with_registry(tree, offsets, &WgpuRendererRegistry::with_defaults())
}
fn walk_with_registry(
    tree: &AppTree,
    offsets: &HashMap<NodeId, f32>,
    registry: &WgpuRendererRegistry,
) -> (WalkOutput, WalkSnapshot) {
    walk_app_tree_with_snapshot(
        tree,
        registry,
        &WalkOptions {
            viewport: Size::new(400.0, 240.0),
            theme: WgpuTheme::default(),
            text_system: &BitmapTextSystem,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        },
    )
    .unwrap()
}

#[test]
fn text_field_frame_follows_layout_and_rejects_unsupported_transforms() {
    let mut tree = AppTree::new();
    let field = tree
        .push_text_field(tree.root(), "Jo", "Name", "w-40 h-10", false, false, None)
        .unwrap();
    let (_, snapshot) = walk(&tree, &HashMap::new());
    assert_eq!(snapshot.frames.get(field), Ok(rect(&snapshot, field)));
    tree.set_rotation(field, 0.1);
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(field),
        Err(FrameError::UnsupportedRotation)
    );
}

#[test]
fn checkbox_progress_and_slider_frames_require_the_builtin_renderer_and_layout_position() {
    use mikui_graphics::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
    struct Replacement(&'static str);
    impl WgpuRenderable for Replacement {
        fn type_name(&self) -> &str {
            self.0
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

    let mut tree = AppTree::new();
    let id = tree
        .push_custom(tree.root(), "checkbox", serde_json::json!({}), "w-8 h-8")
        .unwrap();
    let offsets = HashMap::new();
    let (paint, snapshot) = walk(&tree, &offsets);
    let frame = snapshot.frames.get(id).unwrap();
    assert_eq!(frame, rect(&snapshot, id));
    assert_eq!(frame.size, Size::new(32.0, 32.0));
    assert!(paint.hit_tests[0].rect.size.width > frame.size.width);
    let mut registry = WgpuRendererRegistry::with_defaults();
    registry.register(Replacement("checkbox"));
    assert_eq!(
        walk_with_registry(&tree, &offsets, &registry)
            .1
            .frames
            .get(id),
        Err(FrameError::UnsupportedRenderer)
    );
    tree.set_custom_props(id, &serde_json::json!({"x": 20}));
    assert_eq!(
        walk(&tree, &offsets).1.frames.get(id),
        Err(FrameError::UnsupportedRenderer)
    );

    for kind in ["progress", "slider"] {
        let id = tree
            .push_custom(
                tree.root(),
                kind,
                serde_json::json!({"value": 2.5}),
                "w-40 h-2",
            )
            .unwrap();
        let (_, snapshot) = walk_with_registry(&tree, &offsets, &registry);
        assert_eq!(snapshot.frames.get(id), Ok(rect(&snapshot, id)));
        registry.register(Replacement(kind));
        assert_eq!(
            walk_with_registry(&tree, &offsets, &registry)
                .1
                .frames
                .get(id),
            Err(FrameError::UnsupportedRenderer)
        );
        tree.set_custom_props(id, &serde_json::json!({"y": 2}));
        assert_eq!(
            walk(&tree, &offsets).1.frames.get(id),
            Err(FrameError::UnsupportedRenderer)
        );
    }
}
fn rect(s: &WalkSnapshot, id: NodeId) -> Rect {
    let r = s.layout.get(id).unwrap();
    Rect::new(
        Point::new(r.origin.x, r.origin.y),
        Size::new(r.size.width, r.size.height),
    )
}
fn scale(r: Rect, pivot: Point, factor: f32) -> Rect {
    let x = pivot.x + (r.origin.x - pivot.x) * factor;
    let y = pivot.y + (r.origin.y - pivot.y) * factor;
    let far_x = pivot.x + (r.width_end() - pivot.x) * factor;
    let far_y = pivot.y + (r.height_end() - pivot.y) * factor;
    Rect::new(
        Point::new(x.min(far_x), y.min(far_y)),
        Size::new((far_x - x).abs(), (far_y - y).abs()),
    )
}
#[test]
fn nested_scroll_and_scale_clip_in_the_scope_where_each_viewport_is_pushed() {
    let mut tree = AppTree::new();
    let outer = tree.push_scroll_area(tree.root(), "w-64 h-32").unwrap();
    tree.push_text(outer, "spacer", TextVariant::Body, "h-8")
        .unwrap();
    let inner = tree.push_scroll_area(outer, "w-48 h-32 shrink-0").unwrap();
    tree.push_text(inner, "spacer", TextVariant::Body, "h-8")
        .unwrap();
    let button = tree
        .push_button(inner, "clipped", ButtonVariant::Primary, "w-40 h-16", None)
        .unwrap();
    for row in 0..24 {
        tree.push_text(inner, format!("tail {row}"), TextVariant::Body, "py-2")
            .unwrap();
        tree.push_text(outer, format!("tail {row}"), TextVariant::Body, "py-2")
            .unwrap();
    }
    tree.set_scale(tree.root(), 0.9);
    tree.set_scale(outer, 0.8);
    tree.set_scale(inner, 1.2);
    tree.set_scale(button, -1.5);
    let offsets = HashMap::from([(outer, 8.0), (inner, 20.0)]);
    let (paint, snapshot) = walk(&tree, &offsets);
    assert_eq!(paint.scroll_offsets[&outer], 8.0);
    assert_eq!(paint.scroll_offsets[&inner], 20.0);
    // Independently apply the nested transforms from the innermost scope out.
    let root_pivot = Point::new(200.0, 120.0);
    let outer_map = |r| {
        scale(
            scale(r, rect(&snapshot, outer).center(), 0.8),
            root_pivot,
            0.9,
        )
    };
    let inner_map = |r| outer_map(scale(r, rect(&snapshot, inner).center(), 1.2));
    let transformed = inner_map(scale(
        rect(&snapshot, button),
        rect(&snapshot, button).center(),
        -1.5,
    ));
    let expected = transformed
        .intersect(inner_map(paint.scroll_viewports[&inner].rect))
        .intersect(outer_map(paint.scroll_viewports[&outer].rect))
        .intersect(Rect::new(Point::new(0.0, 0.0), snapshot.frames.viewport()));
    let actual = snapshot.frames.get(button).unwrap_or_else(|e| panic!("{e:?}; expected={expected:?}; transformed={transformed:?}; outer={:?}; inner={:?}; button={:?}; clips={:?}", rect(&snapshot, outer), rect(&snapshot, inner), rect(&snapshot, button), paint.scroll_viewports));
    for (a, b) in [
        (actual.origin.x, expected.origin.x),
        (actual.origin.y, expected.origin.y),
        (actual.size.width, expected.size.width),
        (actual.size.height, expected.size.height),
    ] {
        assert!((a - b).abs() < 0.001, "{actual:?} != {expected:?}");
    }
    assert!(actual.size.height < transformed.size.height);
    tree.set_scale(button, 0.0);
    assert_eq!(
        walk(&tree, &offsets).1.frames.get(button),
        Err(FrameError::FullyClipped)
    );
    assert_eq!(
        snapshot.frames.get(button),
        Ok(actual),
        "retained frames are owned"
    );
}
#[test]
fn omission_offscreen_rotation_opacity_and_generation_fail_closed() {
    let mut tree = AppTree::new();
    let scroll = tree.push_scroll_area(tree.root(), "w-64 h-32").unwrap();
    let gone = tree
        .push_button(scroll, "gone", ButtonVariant::Primary, "h-8", None)
        .unwrap();
    for row in 0..24 {
        tree.push_text(scroll, format!("spacer {row}"), TextVariant::Body, "py-2")
            .unwrap();
    }
    let offscreen = tree
        .push_button(scroll, "later", ButtonVariant::Primary, "h-8", None)
        .unwrap();
    let hidden = tree
        .push_button(scroll, "hidden", ButtonVariant::Primary, "hidden", None)
        .unwrap();
    let (_, start) = walk(&tree, &HashMap::new());
    assert_eq!(start.frames.get(offscreen), Err(FrameError::FullyClipped));
    assert_eq!(start.frames.get(hidden), Err(FrameError::MissingLayout));
    let offsets = HashMap::from([(scroll, 96.0)]);
    assert_eq!(
        walk(&tree, &offsets).1.frames.get(gone),
        Err(FrameError::FullyClipped)
    );
    tree.set_rotation(scroll, 0.3);
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(gone),
        Err(FrameError::UnsupportedRotation)
    );
    tree.set_rotation(scroll, 0.0);
    tree.set_opacity(scroll, 0.0);
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(gone),
        Err(FrameError::Invisible)
    );
    tree.set_opacity(scroll, 1.0);
    tree.remove_node(gone).unwrap();
    let reused = tree
        .push_button(scroll, "new", ButtonVariant::Primary, "", None)
        .unwrap();
    assert_ne!(gone, reused);
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(gone),
        Err(FrameError::MissingLayout)
    );
    assert!(
        start.frames.get(gone).is_ok(),
        "old snapshot is retained, not current authority"
    );
    tree.get_mut(scroll).unwrap().transform.scale = f32::NAN;
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(reused),
        Err(FrameError::InvalidGeometry)
    );
}

#[test]
fn scene_viewport_and_unsupported_renderer_are_not_raw_layout_fallbacks() {
    let mut tree = AppTree::new();
    let source = tree
        .push_button(tree.root(), "outside", ButtonVariant::Primary, "", None)
        .unwrap();
    tree.set_scale(tree.root(), 2.0);
    let (_, snapshot) = walk(&tree, &HashMap::new());
    assert!(snapshot.layout.get(source).is_some());
    assert_eq!(snapshot.frames.get(source), Err(FrameError::FullyClipped));
    tree.set_scale(tree.root(), 1.0);
    let custom = tree
        .push_custom(
            tree.root(),
            "toggle",
            serde_json::json!({"checked": false}),
            "",
        )
        .unwrap();
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(custom),
        Err(FrameError::UnsupportedRenderer)
    );
    tree.set_rotation(tree.root(), std::f32::consts::FRAC_PI_2);
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(source),
        Err(FrameError::UnsupportedRotation)
    );
}
