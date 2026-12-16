//! Enabled and disabled single thumbs from the pinned Slider row.
use mikui_core::components::{Slider, View};

pub fn recipe() -> View {
    let range = || Slider::new().max(100.0).step(1.0);
    // Grow from zero so the intrinsic track cannot widen a narrow preview.
    View::new().class("flex max-w-80").child(
        View::new()
            .class("flex flex-col flex-1 w-0 gap-4")
            .child(range().value(60.0))
            .child(range().value(30.0).disabled(true)),
    )
}
