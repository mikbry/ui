//! A Scroll Area with both bars and a very long one, for
//! `verify-scroll-area-bars.mjs`. It is not an example: no viewer list names it.
use mikui_core::components::{ScrollArea, Skeleton, View};

/// An area over content of a fixed size, as the reference's page has it. A
/// `Skeleton` states its size in both renderers; no compiled class is this long.
fn sample(name: &str, width: f32, height: f32) -> (View, ScrollArea) {
    let area = ScrollArea::new()
        .class("h-72 w-48 shrink-0 rounded-md border")
        .child(Skeleton::new().width(width).height(height));
    (View::new().class(format!("sample-id-{name}")), area)
}

/// Padding around content that overflows: a direct child, and a child of a
/// narrow and short box.
fn padded(name: &str, deep: bool) -> View {
    let content = Skeleton::new().width(500.0).height(600.0);
    let area = ScrollArea::new()
        .class("h-72 w-48 shrink-0 rounded-md border p-4")
        .horizontal_scrollbar();
    let area = if deep {
        area.child(View::new().class("w-24 h-24 shrink-0").child(content))
    } else {
        area.child(content)
    };
    View::new().class(format!("sample-id-{name}")).child(area)
}

pub(super) fn examples() -> View {
    let (both_frame, both) = sample("both", 500.0, 600.0);
    let (long_frame, long) = sample("long", 100.0, 20000.0);
    // Two in a row: all of them must be in the check's window.
    let row = || View::new().class("flex gap-12");
    let page = View::new()
        .class("flex flex-col gap-12 p-12")
        .child(
            row()
                .child(both_frame.child(both.horizontal_scrollbar()))
                .child(padded("padded", false)),
        )
        .child(
            row()
                .child(long_frame.child(long))
                .child(padded("deep", true)),
        );
    #[cfg(target_arch = "wasm32")]
    let page = {
        use mikui_core::layout::Direction;
        let query = web_sys::window()
            .and_then(|window| window.location().search().ok())
            .unwrap_or_default();
        let rtl = query
            .trim_start_matches('?')
            .split('&')
            .any(|pair| pair == "dir=rtl");
        page.direction(if rtl { Direction::Rtl } else { Direction::Ltr })
    };
    page
}
