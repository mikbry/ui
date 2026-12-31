//! The six Tabs examples, composed as the pinned reference composes them.
use mikui::View;

use super::viewer_rows::Rows;

mod demo;
mod disabled;
mod icons;
mod line;
mod rtl;
mod vertical;

use demo::demo;
use disabled::disabled;
use icons::icons;
use line::line;
use rtl::rtl;
use vertical::vertical;

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-tabs-rows.json"))
        .sample("demo", demo())
        .sample("line", line())
        .sample("vertical", vertical())
        .sample("disabled", disabled())
        .sample("icons", icons())
        .sample("rtl", rtl())
        .finish()
}
