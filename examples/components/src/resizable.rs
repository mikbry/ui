use std::error::Error;

use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};
use mikui_graphics::{components::label, CornerRadii, Insets, Quad, WgpuApp};
use mikui_runtime::NodeId;

pub fn mount(app: &mut WgpuApp, parent: NodeId) -> Result<(), Box<dyn Error>> {
    let limits = PanelLimits {
        min: 20.0,
        max: 75.0,
    };
    for (axis, rtl, primary_label) in [
        (ResizableOrientation::Horizontal, false, "Horizontal"),
        (ResizableOrientation::Vertical, false, "Vertical"),
        (ResizableOrientation::Horizontal, true, "Horizontal RTL"),
    ] {
        app.mount_resizable(
            parent,
            "h-48",
            Resizable::new(axis, 40.0, limits, limits).expect("valid demo limits"),
            rtl,
            move |scene, theme, index, panel| {
                scene.quad(Quad {
                    rect: panel,
                    fill: [theme.tokens.muted, theme.tokens.surface_sunken][index],
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                });
                label(
                    scene,
                    panel.inset(Insets::all(12.0)),
                    [primary_label, "Secondary"][index],
                    theme.body_style(),
                );
            },
        )?;
    }
    Ok(())
}
