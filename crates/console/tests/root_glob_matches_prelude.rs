//! #565: `use mikui_console::*;` must resolve to the same names as
//! `use mikui_console::prelude::*;` — the crate root re-exports the same
//! contract instead of requiring the `prelude` module.
//!
//! Deliberately avoids `use mikui_console::prelude::*;` so a regression
//! that stops re-exporting a name at the crate root — while leaving
//! `prelude` untouched — still fails here.

use mikui_console::*;

#[test]
fn root_glob_exposes_the_same_contract_types_as_prelude() {
    fn assert_send_or_anything<T>() {}
    assert_send_or_anything::<Button>();
    assert_send_or_anything::<View>();
    assert_send_or_anything::<Text>();
    assert_send_or_anything::<ButtonVariant>();
    assert_send_or_anything::<TextVariant>();
    assert_send_or_anything::<MikuiError>();
}

#[test]
fn root_glob_console_backend_accepts_a_component_tree() {
    let app = Mikui::new().expect("console init should succeed without a real TTY");
    let _app = app
        .child(Text::new("hello"))
        .child(View::new().child(Button::new("ok")));

    fn assert_send_or_anything<T>() {}
    assert_send_or_anything::<ConsoleApp>();
    assert_send_or_anything::<ConsoleRenderer>();
}
