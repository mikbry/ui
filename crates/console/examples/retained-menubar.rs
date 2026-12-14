//! Remote Menubar actions update the live tree without writing over retained rows.
use mikui_console::{toast::ToastVariant, Mikui};
use mikui_core::{
    components::{menubar, AlertDialog, Button, ToastViewport},
    input::Key,
};
use mikui_runtime::{ActionId, AppTree, ButtonVariant, TextVariant};
use serde_json::json;
use std::time::{Duration, Instant};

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
    let fresh = std::env::args().any(|arg| arg == "--fresh");
    if std::env::args().any(|arg| arg == "--toast") {
        let stack = app.toasts();
        stack
            .borrow_mut()
            .push(ToastVariant::Success, "Saved", None);
        let (sender, input) = std::sync::mpsc::channel();
        let app = app
            .child(Button::new("Notify and focus bar").on_press(move || {
                stack.borrow_mut().push(
                    ToastVariant::Info,
                    "Temporary",
                    Some(Instant::now() + Duration::from_secs(2)),
                );
                // Forward a host direction while the expiry timer is armed.
                sender.send(Key::Up).unwrap();
            }))
            .child(AlertDialog::new("Delete").title("Confirm deletion"))
            .child(ToastViewport::default());
        if fresh {
            app.run_with_menubar_input(input)
        } else {
            app.run_retained_with_menubar_input(input)
        }
    } else if fresh {
        app.run()
    } else {
        app.run_retained()
    }
}
