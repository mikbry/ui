//! Noninteractive Aspect Ratio smoke through the current console wrapper.
//! cargo run -p console-showcase --bin aspect-ratio --locked
use mikui::prelude::{AspectRatio, Mikui, Text, View};

fn main() -> Result<(), mikui::MikuiError> {
    let mut column = View::new();
    for (width, height) in [(16, 9), (1, 1), (9, 16)] {
        column = column.child(
            View::new().class("max-w-20").child(
                AspectRatio::new()
                    .ratio(width, height)
                    .child(Text::new(format!("{width}:{height}"))),
            ),
        );
    }
    Mikui::new()?.child(column).run()
}
