use std::error::Error;
use std::time::{Duration, Instant};

use mikui_core::components::{Button, LowerToTree, Text, TextField, ToastPlacement, ToastViewport};
use mikui_core::headless::toast::ToastVariant;
use mikui_graphics::WgpuApp;
use mikui_runtime::NodeId;

pub fn mount(
    app: &mut WgpuApp,
    parent: NodeId,
    notify: impl Fn(NodeId) + 'static,
) -> Result<NodeId, Box<dyn Error>> {
    let mount = {
        let mut core = app.core().expect("retained catalogue").borrow_mut();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let mount = ToastViewport::new(ToastPlacement::BottomRight)
            .lower_to_tree(tree, parent, &registry)?;
        Text::new(
            "Type in the field while a notification expires. Use - to minimise or x to dismiss.",
        )
        .lower_to_tree(tree, parent, &registry)?;
        TextField::new("")
            .placeholder("Keep typing here")
            .class("w-64")
            .lower_to_tree(tree, parent, &registry)?;
        Button::new("Show toast")
            .class("w-40")
            .on_press(move || notify(mount))
            .lower_to_tree(tree, parent, &registry)?;
        mount
    };
    app.push_toast(mount, ToastVariant::Info, "Stays until dismissed", None)
        .ok_or("missing Toast viewport")?;
    show(app, mount);
    Ok(mount)
}

pub fn show(app: &mut WgpuApp, mount: NodeId) {
    // A queued click from a preview already removed has no live mount.
    app.push_toast(
        mount,
        ToastVariant::Success,
        "Changes saved",
        Some(Instant::now() + Duration::from_secs(4)),
    );
}

mod smoke;
pub use smoke::WindowSmoke;
