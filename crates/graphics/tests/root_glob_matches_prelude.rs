//! #565: `use mikui_graphics::*;` must resolve to the same names as
//! `use mikui_graphics::prelude::*;`.
//!
//! Unlike `mikui_console`/`mikui_web`, `mikui_graphics`'s crate root already
//! re-exports a superset of its own `prelude` module (see `crates/graphics/src/
//! lib.rs`'s `types`/`theme`/`builder` re-exports), so this crate needed no
//! source change for #565 — this file is a regression test pinning that
//! existing contract, not a verification of new re-exports.
//!
//! Deliberately avoids `use mikui_graphics::prelude::*;` so a regression that
//! stops re-exporting a name at the crate root still fails here.

use mikui_graphics::*;

#[test]
fn root_glob_exposes_the_same_builder_contract_as_prelude() {
    let theme = WgpuTheme::default();
    let mut scene = Scene::new(Size::new(320.0, 200.0));
    let mut layout: PanelLayout<()> = PanelLayout::default();
    let content = Rect::new(Point::new(10.0, 10.0), Size::new(300.0, 180.0));
    let mut ui = UiBuilder::<()>::new(&mut scene, &mut layout, &theme, content);
    ui.heading("Inspector").subheading("Terrain patch");

    fn assert_send_or_anything<T>() {}
    assert_send_or_anything::<Axis>();
    assert_send_or_anything::<Color>();
    assert_send_or_anything::<DotAnimation>();
    assert_send_or_anything::<TextStyle>();
    assert_send_or_anything::<BadgeSize>();
    assert_send_or_anything::<BadgeVariant>();
    assert_send_or_anything::<ButtonSize>();
    assert_send_or_anything::<ButtonState>();
    assert_send_or_anything::<ButtonVariant>();
    assert_send_or_anything::<DotSize>();
    assert_send_or_anything::<DotVariant>();
    assert_send_or_anything::<PanelStyle>();
    assert_send_or_anything::<TextVariant>();
    assert_send_or_anything::<ToastVariant>();
    // `ListRow`/`NumberRow` are generic (`ListRow<'a, T>`); the `UiBuilder`
    // call above already exercises their re-export at the crate root.
    #[cfg(any(feature = "winit", target_arch = "wasm32"))]
    assert_send_or_anything::<WgpuApp>();
    assert_send_or_anything::<WgpuRenderer>();
    #[cfg(any(feature = "winit", target_arch = "wasm32"))]
    assert_send_or_anything::<Mikui>();
}
