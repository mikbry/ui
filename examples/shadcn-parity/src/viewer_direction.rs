//! The pinned Direction page embeds the same localized Card as the Card page.
use super::{viewer_card::rtl, viewer_rows::Rows};
use mikui_core::components::View;

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-direction-rows.json"))
        .sample("rtl", rtl())
        .finish()
}
