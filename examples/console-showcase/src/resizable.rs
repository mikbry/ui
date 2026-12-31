use mikui::console::ConsoleResizable;
use mikui::prelude::*;

#[allow(deprecated)] // the showcase still runs on `Mikui`
pub fn run() -> Result<(), mikui::MikuiError> {
    let limits = PanelLimits {
        min: 20.0,
        max: 80.0,
    };
    let split = |orientation| HeadlessResizable::new(orientation, 50.0, limits, limits).unwrap();

    Mikui::new()?
        .child(Text::new("Resizable panels"))
        .child(ConsoleResizable::new(
            split(ResizableOrientation::Horizontal),
            3,
            View::new()
                .child(Text::new("Left pane"))
                .child(TextField::new("").placeholder("Edit within the pane")),
            Text::new("Right pane"),
        ))
        .child(Text::new("Vertical split"))
        .child(ConsoleResizable::new(
            split(ResizableOrientation::Vertical),
            7,
            Text::new("Top pane"),
            Text::new("Bottom pane"),
        ))
        .run_retained()
}
