//! #565: `use mikui::*;` must resolve to the same names as
//! `use mikui::prelude::*;` — the crate root re-exports the same contract
//! types the `prelude` module does, instead of requiring it.
//!
//! This file deliberately avoids `use mikui::prelude::*;` (see
//! `bridge_smoke.rs` for the prelude-import equivalent of these checks) so a
//! regression that stops re-exporting a name at the crate root — while
//! leaving `prelude` untouched — still fails here.

use mikui::*;

#[test]
fn root_glob_exposes_the_same_contract_types_as_prelude() {
    fn assert_send_or_anything<T>() {}
    assert_send_or_anything::<Button>();
    assert_send_or_anything::<View>();
    assert_send_or_anything::<Text>();
    assert_send_or_anything::<MikuiError>();
    assert_send_or_anything::<ThemeMode>();
}

#[cfg(mikui_renderer = "console")]
#[allow(deprecated)] // covers an old entry point until it is removed
#[test]
fn root_glob_console_backend_accepts_a_component_tree() {
    let app = Mikui::new().expect("console init should succeed without a real TTY");
    let _app = app
        .child(Text::new("hello"))
        .child(View::new().class("flex").child(Button::new("ok")));
}

/// #566: `app()` must resolve through `use mikui::*;` just like it does
/// through `use mikui::prelude::*;` — the free function follows the same
/// root/prelude mirroring contract #565 already established for `Mikui`.
#[cfg(mikui_renderer = "console")]
#[allow(deprecated)] // covers an old entry point until it is removed
#[test]
fn root_glob_exposes_the_app_free_function() {
    let app = app().expect("console init should succeed without a real TTY");
    let _app = app.child(Text::new("hello"));
}

#[cfg(all(feature = "wgpu", feature = "slug", not(target_arch = "wasm32")))]
#[test]
fn graphics_module_exposes_the_slug_font_types() {
    fn assert_send_or_anything<T>() {}
    assert_send_or_anything::<mikui::graphics::CompositeTextSystem>();
    assert_send_or_anything::<mikui::graphics::FontId>();
}

#[test]
fn root_glob_exposes_state_and_async_names() {
    fn named<T>() {}
    named::<(
        State<u8>,
        Resource<u8, u8>,
        ResourceError<u8>,
        Task,
        Remote<u8>,
    )>();
    #[cfg(not(target_arch = "wasm32"))]
    {
        named::<Stop>();
        let _not_run = || spawn_blocking(|_| 0u8);
    }
}

#[test]
fn root_glob_exposes_the_svg_parser() {
    let _: fn(&str) -> Result<VectorDocument, SvgError> = parse_svg;
}

#[test]
fn root_glob_has_the_component_and_headless_names() {
    fn component(_: impl Component) {}
    fn named<T>() {}

    // A logic type would not implement `Component`.
    component(Dialog::new("Open", "Title"));
    component(Drawer::new(Button::new("Open"), "Title"));
    component(NavigationMenu::new("Main"));
    component(Select::new());
    component(Combobox::new("Framework"));

    named::<(
        HeadlessDialog,
        HeadlessDrawer,
        HeadlessNavigationMenu,
        HeadlessSelect,
        HeadlessCombobox,
        HeadlessDropdown,
        HeadlessSheet,
        HeadlessSidebar,
        HeadlessResizable,
    )>();
    named::<(TextFieldKind, StateError, FieldWidth, Calendar, Carousel)>();
    named::<(
        CodeBlock,
        DropdownMenu,
        MenuEntry,
        Questionnaire,
        ToastViewport,
    )>();

    named::<(ToastStack, Toast, ToastId, ToastTarget, ToastVariant)>();

    // The size is the one the component takes.
    component(Button::new("ok").size(ButtonSize::Icon));
    named::<HeadlessButtonSize>();
}
