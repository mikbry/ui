//! Text-only profile previews using the registry's link-style example.
use mikui_core::components::{HoverCard, View};

pub fn recipe() -> View {
    View::new()
        .class("flex flex-col items-center gap-24")
        .child(HoverCard::new("@nextjs").content("The React Framework, maintained by @vercel."))
        .child(HoverCard::new("@vercel").content("Creators of Next.js."))
}
