//! Remote Menubar actions update the live tree without writing over retained rows.
use mikui_console::Mikui;
use mikui_core::components::{menubar, Button};
use mikui_runtime::TextVariant;
use serde_json::json;

fn main() -> std::io::Result<()> {
    let mut core = mikui_core::components::Mikui::new().child(Button::new("Before"));
    let tree = core.tree_mut();
    let status = tree
        .push_text(tree.root(), "Opened 0", TextVariant::Body, "")
        .unwrap();
    let open = tree.actions_mut().register_remote();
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
    // PTY failure control: unwind while the session owns mouse capture.
    let panic_on_open = std::env::args().any(|arg| arg == "--panic-on-open");
    let mut count = 0;
    tree.actions_mut().set_remote_hook(move |tree, action| {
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
