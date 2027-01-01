use mikui::{Badge, BadgePalette, View};

pub fn colors() -> View {
    View::new()
        .class("w-full flex flex-wrap items-center justify-center gap-2")
        .child(Badge::new("Blue").palette(BadgePalette::BLUE))
        .child(Badge::new("Green").palette(BadgePalette::GREEN))
        .child(Badge::new("Sky").palette(BadgePalette::SKY))
        .child(Badge::new("Purple").palette(BadgePalette::PURPLE))
        .child(Badge::new("Red").palette(BadgePalette::RED))
}
