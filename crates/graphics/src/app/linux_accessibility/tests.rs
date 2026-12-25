use super::super::retained_accessibility::tests::{
    avatar_fixture, find, fixture, heading_fixture, SIZE,
};
use super::*;

#[test]
fn avatar_alternatives_are_passive_labels() {
    let mut owner = avatar_fixture();
    let frame = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| {
                nodes(snapshot, walk, providers, SIZE, "Title", true, None)
            },
        )
        .unwrap();
    for (name, role) in [("CN", Role::Image), ("JD", Role::Label)] {
        let leaf = frame.iter().find(|node| node.name == name).unwrap();
        assert_eq!(leaf.role, role);
        assert!(!leaf.live && !leaf.focusable && !leaf.focused && !leaf.press);
    }
}

#[test]
fn headings_remain_readable_live_text_without_button_actions() {
    let (mut owner, title) = heading_fixture();
    let frame = owner
        .turn(
            SIZE,
            || {},
            |_| {},
            |_| true,
            |snapshot, walk, _, providers| {
                nodes(snapshot, walk, providers, SIZE, "Title", true, Some(title))
            },
        )
        .unwrap();
    let heading = frame.iter().find(|node| node.name == "Été").unwrap();
    assert_eq!((heading.role, heading.level), (Role::Heading, 4));
    assert!(heading.live && !heading.press && !heading.focusable);
}

#[test]
fn presented_nodes_match_zoomed_bounds_routes_and_window_focus() {
    let (mut owner, source, _) = fixture();
    let mut project = |active| {
        owner
            .turn(
                SIZE,
                || {},
                |app| {
                    app.set_focused_node(Some(source));
                },
                |_| true,
                |snapshot, walk, _, providers| {
                    let live = snapshot.get(find(snapshot, "Status")).unwrap().source;
                    nodes(snapshot, walk, providers, SIZE, "Title", active, live)
                },
            )
            .unwrap()
    };
    let frame = project(true);
    let [root, group, label, button, disabled] = frame.as_slice() else {
        panic!("missing projected nodes");
    };
    assert_eq!(
        (root.id, root.role, root.name.as_str()),
        (0, Role::Frame, "Title")
    );
    assert_eq!(root.bounds, [0, 0, 800, 480]);
    assert_eq!((group.parent, group.role), (root.id, Role::Panel));
    assert_eq!((label.parent, label.role), (group.id, Role::Label));
    assert!(label.live && !label.press && !label.focusable);
    assert_eq!((button.parent, button.role), (group.id, Role::Button));
    assert_eq!(button.bounds, [0, 60, 160, 90]);
    assert!(button.focused && button.focusable && button.press && !button.disabled);
    assert!(disabled.disabled && !disabled.press && !disabled.focusable);
    // The window stays active while a button inside it holds focus.
    assert!(root.active && !root.focused);
    assert!(frame.iter().skip(1).all(|node| !node.active));
    let inactive = project(false);
    assert!(inactive.iter().all(|node| !node.focused && !node.active));
    assert_eq!(button.id, inactive[3].id);
}

#[test]
fn progress_exports_the_live_status_without_button_actions() {
    use crate::WgpuRendererRegistry;
    use mikui_core::components::{Mikui, Progress};

    let core = Mikui::new().child(Progress::new("Upload").max(4.).value(1.));
    let source = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut owner = Owner::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    ))
    .unwrap();
    let project = |owner: &mut Owner| {
        owner
            .turn(
                SIZE,
                || {},
                |_| {},
                |_| true,
                |snapshot, walk, _, providers| {
                    nodes(snapshot, walk, providers, SIZE, "", true, Some(source))
                        .into_iter()
                        .find(|node| node.name == "Upload")
                        .unwrap()
                },
            )
            .unwrap()
    };
    let upload = project(&mut owner);
    assert_eq!(upload.role, Role::ProgressBar);
    assert_eq!(upload.description, "25%");
    assert!(!upload.focusable && !upload.focused && !upload.press && !upload.live);

    owner.change(|app| {
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_custom_props(source, &serde_json::json!({"a11y": {"name": "Upload"}}));
    });
    let pending = project(&mut owner);
    assert_eq!(pending.id, upload.id);
    assert_eq!(pending.role, Role::ProgressBar);
    assert_eq!(pending.description, "In progress");
}

#[test]
fn rebinding_and_successful_omission_retire_exported_paths() {
    let (mut owner, source, _) = fixture();
    let mut frame = |change: fn(&mut WgpuApp, NodeId), presented| {
        owner.turn(
            SIZE,
            || {},
            |app| change(app, source),
            |_| presented,
            |snapshot, walk, _, providers| {
                nodes(snapshot, walk, providers, SIZE, "", true, None)
                    .into_iter()
                    .find(|node| node.name == "Run")
                    .map(|node| node.id)
            },
        )
    };
    let unchanged = |_: &mut WgpuApp, _: NodeId| {};
    let initial = frame(unchanged, true).unwrap().unwrap();
    assert_eq!(frame(unchanged, false), None);
    assert_eq!(frame(unchanged, true), Some(Some(initial)));
    let replaced = frame(
        |app, source| {
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            let action = tree.actions_mut().register_local(|_| {});
            tree.set_button_props(
                source,
                "Run",
                mikui_runtime::ButtonVariant::Primary,
                Some(action),
            );
        },
        true,
    )
    .unwrap()
    .unwrap();
    assert_ne!(initial, replaced);
    assert_eq!(
        frame(
            |app, source| {
                app.core()
                    .unwrap()
                    .borrow_mut()
                    .tree_mut()
                    .set_class(source, "hidden")
                    .unwrap();
            },
            true
        ),
        Some(None)
    );
    let restored = frame(
        |app, source| {
            app.core()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .set_class(source, "")
                .unwrap();
        },
        true,
    )
    .unwrap()
    .unwrap();
    assert!(restored > replaced);
}
