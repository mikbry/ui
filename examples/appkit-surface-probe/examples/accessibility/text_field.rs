//! Foreground AX queries and native text input on the presented surface.
use super::super::native;
use super::{
    children, frame, press, sel_registerName, send0, send1, text, Bool, Id, Retained, Surface,
};
use mikui_graphics::app::AppKitAccessibility;
use mikui_native::appkit::AppKitWindow;

pub(super) fn exercise(
    window: &AppKitWindow,
    owner: &mut AppKitAccessibility<'_>,
    surface: &mut Surface<'_>,
    button: Id,
) -> Retained {
    use mikui_core::components::{Label, LowerToTree, ScrollArea, TextField, View};
    use mikui_graphics::input_router::appkit::AppKitInputRouter;
    use mikui_native::appkit::{AppKitTextCaret, AppKitTextEditKind};
    use mikui_runtime::NodeKind;

    let view = window.content_view().as_raw().as_ptr();
    let result = owner.update(
        |app| {
            let mut row = View::new()
                .class("flex items-center gap-2 h-12")
                .child(Label::new("Name").for_id("name"))
                .child(
                    TextField::new("Jo")
                        .id("name")
                        .placeholder("Full name")
                        .class("w-32"),
                )
                .child(
                    TextField::new("")
                        .placeholder("Locked")
                        .disabled(true)
                        .class("w-32"),
                );
            let mut core = app.core().unwrap().borrow_mut();
            let registry = core.registry().clone();
            let tree = core.tree_mut();
            row.lower_to_tree(tree, tree.root(), &registry).unwrap();
        },
        |app| surface.present(app),
    );
    assert!(result.presented && result.published);
    let group = unsafe { Retained::new(children(view)[1]) };
    let controls = unsafe { children(group.0) };
    assert_eq!(controls.len(), 3);
    let field = unsafe { Retained::new(controls[1]) };
    let disabled = controls[2];
    let initial = unsafe { frame(field.0) };
    let focused = |id| unsafe { send0::<Bool>(id, c"isAccessibilityFocused") != Bool::from(false) };
    let request = |id| unsafe { send1::<_, ()>(id, c"setAccessibilityFocused:", Bool::from(true)) };
    assert!(focused(button) && !focused(field.0));
    unsafe {
        assert!(initial.width > 0.0 && initial.height > 0.0);
        for (id, name, value, enabled) in [
            (field.0, "Name", "Jo", true),
            (disabled, "Locked", "", false),
        ] {
            assert_eq!(text(id, c"accessibilityRole"), "AXTextField");
            assert_eq!(text(id, c"accessibilityLabel"), name);
            assert_eq!(text(id, c"accessibilityValue"), value);
            assert_eq!(send0::<Id>(id, c"accessibilityParent"), group.0);
            assert_eq!(
                send0::<Bool>(id, c"isAccessibilityEnabled"),
                Bool::from(enabled)
            );
            for (selector, allowed) in [
                (c"setAccessibilityFocused:", enabled),
                (c"accessibilityPerformPress", false),
                (c"setAccessibilityValue:", false),
                (c"setAccessibilitySelectedText:", false),
                (c"setAccessibilitySelectedTextRange:", false),
                (c"setAccessibilitySelectedTextRanges:", false),
                (c"setAccessibilityVisibleCharacterRange:", false),
            ] {
                assert_eq!(
                    send1::<_, Bool>(
                        id,
                        c"isAccessibilitySelectorAllowed:",
                        sel_registerName(selector.as_ptr())
                    ),
                    Bool::from(allowed)
                );
            }
            assert!(!press(id));
        }
    }

    // The host follows retained focus for its input lease. The AX callback
    // itself cannot install a receiver, edit the model or move the caret.
    let mut input = AppKitInputRouter::new(window);
    request(disabled);
    request(field.0);
    assert!(focused(button) && !focused(field.0));
    assert!(window.take_redraw_request());
    let present = |app: &mikui_graphics::WgpuApp,
                   input: &mut AppKitInputRouter<'_>,
                   surface: &mut Surface<'_>| {
        let target = {
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            tree.focused_text_field().map(|id| {
                let NodeKind::TextField(field) = &tree.get(id).unwrap().kind else {
                    unreachable!()
                };
                (id, field.clone())
            })
        };
        if let Some((id, field)) = target {
            assert!(matches!(field.id.as_deref(), Some("name" | "row")));
            if input.router().focused_text_node() != Some(id) {
                let rect = app
                    .hit_test_entries()
                    .iter()
                    .find(|hit| hit.node == id)
                    .unwrap()
                    .rect;
                let scale = f64::from(app.ui_scale());
                let caret = AppKitTextCaret {
                    position: [rect.origin.x, rect.origin.y].map(|v| f64::from(v) * scale),
                    size: [1.0, f64::from(rect.size.height) * scale],
                };
                let anchor = field.anchor.unwrap_or(field.caret);
                let selection = anchor.min(field.caret)..anchor.max(field.caret);
                input
                    .focus_text_input(id, &field.value, selection, caret)
                    .unwrap();
            }
        } else {
            input.blur_text_input();
        }
        surface.present(app)
    };
    let result = owner.redraw(|app| present(app, &mut input, surface));
    assert!(result.action_applied && result.presented && result.published);
    assert!(focused(field.0) && !focused(button));
    let node = input.router().focused_text_node().unwrap();
    let blur = |app: &mut mikui_graphics::WgpuApp| {
        assert!(app
            .core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .blur_text_field());
    };
    let result = owner.update(blur, |app| present(app, &mut input, surface));
    assert!(result.presented && result.published);
    assert!(!focused(field.0) && !focused(button));
    assert!(input.text_input().is_none());

    let result = owner.update(
        |app| {
            assert!(app
                .core()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .focus_text_field(node));
        },
        |app| present(app, &mut input, surface),
    );
    assert!(result.presented && result.published);
    assert!(focused(field.0) && !focused(button));
    assert_eq!(input.router().focused_text_node(), Some(node));
    let result = owner.update(blur, |app| present(app, &mut input, surface));
    assert!(result.presented && result.published);
    assert!(!focused(field.0) && input.text_input().is_none());
    request(field.0);
    let result = owner.redraw(|app| present(app, &mut input, surface));
    assert!(result.action_applied && result.presented && result.published);
    assert!(focused(field.0) && !focused(button));
    assert_eq!(input.router().focused_text_node(), Some(node));
    let version = input.text_input().unwrap().version();
    let responder = unsafe { Retained::new(send0(window.as_raw().as_ptr(), c"firstResponder")) };
    unsafe { native::mark_text(responder.0) };
    let marked = input.pending_text_edit().expect("native marked edit");
    assert_eq!(marked.edit.kind, AppKitTextEditKind::Marked);
    assert_eq!(marked.edit.version.generation, version.generation);
    assert_eq!(marked.edit.state.text, "Jo仮");
    assert_eq!(marked.edit.state.marked, Some(2..5));
    assert!(input.acknowledge_text_edit(marked.edit.version));

    // The preview belongs to the native receiver. Repeating AX Focus must
    // preserve that receiver and publish only the committed document.
    request(field.0);
    let result = owner.redraw(|app| present(app, &mut input, surface));
    assert!(result.action_applied && result.presented && result.published);
    assert_eq!(input.text_input().unwrap().version(), marked.edit.version);
    assert_eq!(unsafe { text(field.0, c"accessibilityValue") }, "Jo");

    window.set_content_size([800.0, 600.0]);
    let result = owner.update(
        |app| {
            app.set_ui_scale(2.0);
            app.set_theme(mikui_graphics::WgpuTheme::dark().with_high_contrast());
        },
        |app| present(app, &mut input, surface),
    );
    assert!(result.presented && result.published);
    unsafe {
        assert_eq!(children(group.0)[1], field.0);
        assert_eq!(frame(field.0).width, initial.width * 2.0);
        assert_eq!(text(field.0, c"accessibilityLabel"), "Name");
        assert_eq!(text(field.0, c"accessibilityValue"), "Jo");
    }
    assert!(focused(field.0));
    assert_eq!(input.text_input().unwrap().version(), marked.edit.version);
    assert_eq!(
        unsafe { send0::<Bool>(responder.0, c"hasMarkedText") },
        Bool::from(true)
    );
    unsafe { native::insert_text(responder.0, c"sé") };
    let routed = input.pending_text_edit().expect("native text commit");
    assert_eq!(routed.edit.kind, AppKitTextEditKind::Committed);
    assert_eq!(routed.edit.version.generation, version.generation);
    assert_eq!(unsafe { text(field.0, c"accessibilityValue") }, "Jo");
    let result = owner.update(
        |app| {
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            assert_eq!(tree.focused_text_field(), Some(routed.node));
            let state = &routed.edit.state;
            assert!(state.selection.is_empty());
            assert!(tree.set_text_field_value(routed.node, &state.text, state.selection.end, None));
        },
        |app| present(app, &mut input, surface),
    );
    assert!(result.presented && result.published);
    assert!(input.acknowledge_text_edit(routed.edit.version));
    assert_eq!(unsafe { children(group.0)[1] }, field.0);
    assert_eq!(unsafe { text(field.0, c"accessibilityValue") }, "José");
    #[cfg(feature = "slug")]
    assert!(surface.renderer.last_frame_slug_bytes() > 0);

    request(button);
    let result = owner.redraw(|app| present(app, &mut input, surface));
    assert!(input.text_input().is_none());
    assert!(result.action_applied && result.presented && result.published);
    assert!(focused(button) && !focused(field.0));
    unsafe { native::insert_text(responder.0, c"late") };
    assert!(input.pending_text_edit().is_none());

    // Shrinking a windowed area retires its editor during layout, after
    // the host callback but before this same frame reaches the surface.
    let mut area = None;
    let result = owner.update(
        |app| {
            let mut rows = ScrollArea::windowed(1, std::num::NonZeroU32::new(40).unwrap(), |_| {
                TextField::new("One").id("row").placeholder("Row")
            })
            .class("w-64 h-16");
            let mut core = app.core().unwrap().borrow_mut();
            let registry = core.registry().clone();
            let tree = core.tree_mut();
            area = Some(rows.lower_to_tree(tree, tree.root(), &registry).unwrap());
        },
        |app| present(app, &mut input, surface),
    );
    assert!(result.presented && result.published);
    let area = area.unwrap();
    let row = super::menubar::find(view, "AXTextField", "Row");
    request(row.0);
    let result = owner.redraw(|app| present(app, &mut input, surface));
    assert!(result.action_applied && result.presented && result.published);
    assert!(focused(row.0) && !focused(button));
    let target = input.router().focused_text_node().unwrap();
    assert_ne!(
        input.text_input().unwrap().version().generation,
        version.generation
    );
    let retired = unsafe { Retained::new(send0(window.as_raw().as_ptr(), c"firstResponder")) };
    let result = owner.update(
        |app| {
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            assert!(tree.set_windowed_count(area, 0));
            assert_eq!(tree.focused_text_field(), Some(target));
        },
        |app| {
            assert_eq!(app.focused_node(), None);
            assert!(app.core().unwrap().borrow().tree().get(target).is_none());
            present(app, &mut input, surface)
        },
    );
    assert!(result.presented && result.published);
    assert!(input.text_input().is_none());
    row.assert_detached();
    assert!(unsafe { send0::<Id>(row.0, c"accessibilityValue") }.is_null());
    window.take_redraw_request();
    request(row.0);
    assert!(!window.take_redraw_request());
    unsafe { native::insert_text(retired.0, c"late") };
    assert!(input.pending_text_edit().is_none());
    println!("Windowed AXTextField retired focus and input before presentation");

    println!(
        "AXTextField Name: Focus, marked text, 2x high contrast, Unicode commit and blur passed"
    );
    field
}
