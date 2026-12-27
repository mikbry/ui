//! The editors of `verify-canvas-text-input.mjs`, in both panes: a single-line
//! and a multi-line field for each shared text input case, and a few for what
//! a tool may not read or write. Not in the viewer's catalogue.
use mikui_core::components::{Combobox, TextField, Textarea, View};
use mikui_core::text_input_cases::cases;
use mikui_runtime::TextFieldKind;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

thread_local! {
    static REPORTS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// Every change report so far, as `[id, text]` pairs.
#[wasm_bindgen]
pub fn debug_text_reports() -> String {
    REPORTS.with_borrow(|reports| serde_json::json!(reports).to_string())
}

fn record(id: &str) -> impl Fn(String) + 'static {
    let id = id.to_owned();
    move |text| REPORTS.with_borrow_mut(|reports| reports.push((id.clone(), text)))
}

fn field(id: &str, value: &str) -> TextField {
    TextField::new(value)
        .id(id)
        .accessible_name(id)
        .class("w-64")
        .on_change(record(id))
}

fn area(id: &str, value: &str) -> Textarea {
    Textarea::new(value)
        .id(id)
        .accessible_name(id)
        .rows(1)
        .class("w-64")
        .on_change(record(id))
}

fn row() -> View {
    View::new().class("flex gap-2")
}

pub(super) fn examples() -> View {
    let mut root = View::new().class("flex flex-col gap-1 p-2");
    // Two cases to a row, so that every field is in the window at once.
    let cases = cases();
    for (pair, two) in cases.chunks(2).enumerate() {
        let mut line = row();
        for (offset, case) in two.iter().enumerate() {
            let index = pair * 2 + offset;
            line = line
                .child(field(&format!("case-{index}-line"), &case.start))
                .child(area(&format!("case-{index}-area"), &case.start));
        }
        root = root.child(line);
    }
    let combo = ["日本語", "日本酒", "中文", "Svelte"]
        .into_iter()
        .fold(Combobox::new("Search"), Combobox::item);
    root.child(
        row()
            .child(field("password", "s3cret-Q7x").kind(TextFieldKind::Password))
            .child(field("disabled", "locked").disabled(true))
            .child(field("readonly", "locked").read_only(true))
            .child(area("disabled-area", "locked").disabled(true)),
    )
    .child(
        row()
            .child(area("readonly-area", "locked").class("readonly w-64"))
            .child(area("line-breaks", "a\r\nbc\r\nd"))
            // Last, so that its popup covers no field.
            .child(combo),
    )
}
