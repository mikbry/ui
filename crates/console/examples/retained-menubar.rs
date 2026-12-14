//! Remote Menubar actions update the live tree without writing over retained rows.
use mikui_console::Mikui;
use mikui_core::components::menubar;
use mikui_runtime::{ActionId, AppTree, ButtonVariant, TextVariant};
use serde_json::json;

fn mount_bar(tree: &mut AppTree, open: ActionId) {
    tree.push_custom(
        tree.root(),
        menubar::TYPE_NAME,
        json!({
            "label": "Commands",
            "menus": [{"label": "File", "items": [
                {"label": "Save", "disabled": true}, {"label": "Open"}
            ]}],
            "actions": [[null, open]],
        }),
        "",
    )
    .unwrap();
}

fn main() -> std::io::Result<()> {
    let mut core = mikui_core::components::Mikui::new();
    let tree = core.tree_mut();
    let late = std::env::args().any(|arg| arg == "--late-mount");
    let mount = late.then(|| tree.actions_mut().register_remote());
    tree.push_button(tree.root(), "Before", ButtonVariant::Primary, "", mount)
        .unwrap();
    let initial = if late { "Waiting" } else { "Opened 0" };
    let status = tree
        .push_text(tree.root(), initial, TextVariant::Body, "")
        .unwrap();
    let open = tree.actions_mut().register_remote();
    if !late {
        mount_bar(tree, open);
    }
    // PTY failure control: unwind while the session owns mouse capture.
    let panic_on_open = std::env::args().any(|arg| arg == "--panic-on-open");
    let mut count = 0;
    let mut mounted = !late;
    tree.actions_mut().set_remote_hook(move |tree, action| {
        if Some(action) == mount {
            if !mounted {
                mount_bar(tree, open);
                tree.set_text(status, "Opened 0");
                mounted = true;
            }
            return;
        }
        assert_eq!(action, open);
        assert!(!panic_on_open, "Menubar PTY panic control");
        count += 1;
        tree.set_text(status, &format!("Opened {count}"));
    });
    let app = Mikui::from_core(core)?;
    if std::env::args().any(|arg| arg == "--fresh") {
        app.run()
    } else {
        app.run_retained()
    }
}
