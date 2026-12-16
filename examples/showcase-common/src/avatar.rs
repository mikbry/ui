use mikui_core::components::{Avatar, Image, View};

/// One encoded avatar and one text fallback, shared by all three catalogues.
pub fn recipe() -> View {
    let image = Image::from_encoded(super::CHECKERBOARD_PNG).expect("valid showcase PNG");
    let class = "flex items-center justify-center w-16 h-16 bg-muted";
    View::new()
        .class("flex items-center gap-4")
        .child(Avatar::new("CN").image(image).class(class))
        .child(Avatar::new("JD").class(class))
}
