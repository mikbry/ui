//! Read the catalogue recipe through the actual AppKit child arrays.
use super::super::ax::Document;
use super::{children, Id, Retained, Surface};
use mikui_core::components::LowerToTree;
use mikui_graphics::app::AppKitAccessibility;

pub(super) fn exercise(view: Id, owner: &mut AppKitAccessibility<'_>, surface: &mut Surface<'_>) {
    let mut route = None;
    let result = owner.update(
        |app| {
            let mut core = app.core().unwrap().borrow_mut();
            let registry = core.registry().clone();
            let tree = core.tree_mut();
            let group = tree.push_view(tree.root(), "h-64").unwrap();
            let scroll = tree.push_scroll_area(group, "h-64").unwrap();
            let content = tree.push_view(scroll, "flex flex-col p-8").unwrap();
            showcase_common::typography::preview()
                .lower_to_tree(tree, content, &registry)
                .unwrap();
            route = Some((group, scroll));
        },
        |app| surface.present(app),
    );
    assert!(result.presented && result.published);
    let (group, scroll) = route.unwrap();
    let preview = unsafe { Retained::new(children(view)[1]) };
    let mut document = Document::default();
    for _ in 0..20 {
        if document.read(preview.0) {
            break;
        }
        let result = owner.update(
            |app| assert!(app.scroll_area_by(scroll, 120.0)),
            |app| surface.present(app),
        );
        assert!(result.presented && result.published);
    }
    document.assert_complete();
    let result = owner.update(
        |app| {
            app.core()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .remove_node(group)
                .unwrap();
        },
        |app| surface.present(app),
    );
    assert!(result.presented && result.published);
    assert_eq!(unsafe { children(view) }.len(), 1);
    preview.assert_detached();
    document.assert_removed();
    println!("AppKit Typography passed all 22 names, heading levels, reading order and removal");
}
