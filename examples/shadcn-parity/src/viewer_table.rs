//! The four Table examples. Both hosts share this scene.
use mikui_core::components::View;

use super::{viewer_rows::Rows, viewer_rtl::localized};

mod actions;
mod demo;
mod footer;
mod rtl;

use actions::actions;
use demo::demo;
use footer::footer;
use rtl::rtl;

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-table-rows.json"))
        .sample("demo", demo())
        .sample("footer", footer())
        .sample("actions", actions())
        .sample("rtl", localized(rtl))
        .finish()
}
