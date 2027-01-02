//! Every Separator layout for `measured/` and `verify-separator.mjs`, as the
//! reference's page has them. It is not an example: no viewer list names it.
use mikui_core::components::{
    Button, ButtonGroup, ButtonSize, FieldGroup, Separator, SeparatorOrientation, View,
};
use mikui_core::headless::ButtonVariant;
use mikui_core::layout::Direction;

#[cfg(target_arch = "wasm32")]
fn right_to_left() -> bool {
    web_sys::window()
        .and_then(|window| window.location().search().ok())
        .is_some_and(|search| {
            search
                .trim_start_matches('?')
                .split('&')
                .any(|pair| pair.starts_with("lang=") && pair != "lang=en")
        })
}

#[cfg(not(target_arch = "wasm32"))]
fn right_to_left() -> bool {
    false
}

fn cell(class: &str) -> View {
    View::new().class(format!("w-16 {class}"))
}

fn pair(class: &str, line: Separator, item: &str) -> View {
    View::new()
        .class(class)
        .child(cell(item))
        .child(line)
        .child(cell(item))
}

fn upright(class: &str) -> Separator {
    Separator::new()
        .orientation(SeparatorOrientation::Vertical)
        .class(class)
}

fn button(label: &str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Default)
        .class("w-16")
}

/// The specimen's id is its sample row, as the checks of both renderers read it.
fn specimen(id: &str, frame: View) -> View {
    View::new()
        .class(format!("sample-row sample-id-{id} flex flex-col"))
        .child(View::new().child(View::new().child(frame)))
}

pub(super) fn examples() -> View {
    const ROW: &str = "flex items-center gap-2 w-60";
    const COLUMN: &str = "flex flex-col gap-2 w-60";
    let wrapping = (0..3)
        .fold(View::new(), |row, _| {
            row.child(cell("h-5")).child(upright(""))
        })
        .child(cell("h-5"))
        .class("flex flex-wrap items-center gap-2 w-48");
    let field = View::new()
        .class("w-60")
        .child(FieldGroup::new().separator());
    let group = ButtonGroup::new()
        .child(button("A"))
        .separator()
        .child(button("B"));
    let specimens = [
        ("horizontal", pair(COLUMN, Separator::new(), "h-5")),
        (
            "margin",
            pair(COLUMN, Separator::new().class("my-2"), "h-5"),
        ),
        ("vertical", pair(&format!("{ROW} h-5"), upright(""), "h-5")),
        ("row-auto", pair(ROW, upright(""), "h-5")),
        (
            "row-padding",
            pair(&format!("{ROW} py-3"), upright(""), "h-5"),
        ),
        ("row-wrap", wrapping),
        (
            "row-h4",
            pair(&format!("{ROW} h-10"), upright("h-4"), "h-5"),
        ),
        (
            "row-max-h4",
            pair(&format!("{ROW} h-10"), upright("max-h-4"), "h-5"),
        ),
        (
            "row-max-h10",
            pair(&format!("{ROW} max-h-10"), upright(""), "h-16"),
        ),
        (
            "in-column",
            pair(&format!("{COLUMN} h-24"), upright(""), "h-5"),
        ),
        ("field", field),
        ("button-group", View::new().child(group)),
    ];
    let page = specimens
        .into_iter()
        .fold(View::new(), |page, (id, frame)| {
            page.child(specimen(id, frame))
        })
        .class("flex flex-col items-start gap-4 p-4");
    page.direction(if right_to_left() {
        Direction::Rtl
    } else {
        Direction::Ltr
    })
}
