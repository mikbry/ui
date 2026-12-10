//! Headless parity/conformance snapshot (#577).
//!
//! `mikui_runtime::snapshot::TreeSnapshot` has no computed layout and no
//! resolved theme values — it can't, since `mikui-layout` and `mikui-wgpu`
//! both *depend on* `mikui-runtime` (the reverse dependency would be
//! circular). [`conformance_snapshot`] is the other half: it runs the exact
//! same [`mikui_layout::compute_layout`] pass `crate::walker`'s real paint
//! walk uses, against the caller's own [`WgpuLeafMeasure`] (so it reserves
//! space for whatever the caller's renderer will actually paint — Slug vs.
//! bitmap glyph metrics, real font ids — rather than a second, possibly
//! disagreeing measurer) — proved GPU-free and theme/measurer-compatible by
//! `crates/wgpu/tests/mikui_layout_interop.rs` — and attaches the result to
//! a [`TreeSnapshot`] via [`TreeSnapshot::for_each_node_mut`], so this runs
//! in a plain `cargo test`/CI process: no GPU adapter, no live window,
//! deterministic.
//!
//! ## Scope: no live interaction state, no ambient ancestor state
//!
//! Layout is attached for every node — `compute_layout` already produces a
//! rect for the whole tree, not component-by-component. Theme values are
//! *not*: `render_button`/`render_text_field`/`render_text` each resolve
//! their final paint color against live interaction state this builder has
//! none of (`hover:`/`active:`/`focus:` class overrides driven by a real
//! pointer/keyboard signal) or ambient ancestor state only a real walk
//! tracks (`Text`'s foreground inheritance from an ancestor `Card`/`bg-*`
//! fill, a disabled `Button`'s dim-against-backdrop compositing). See
//! `crate::walker`'s `render_button` doc comment for exactly how much state
//! that resolution needs. Reimplementing it here, from a flat per-node
//! callback with no ancestor/live-state context, risks exactly the
//! "two copies that can drift" bug class #577 exists to catch, so this
//! ships only what needs neither:
//!
//! - An **enabled** `Button`'s idle (unfocused, unhovered, unpressed)
//!   fill/border/text color + label font size — purely a function of
//!   `(variant, size)` via `WgpuTheme::button_style`, through the same
//!   `map_button_variant` mapping `render_button` itself calls. A
//!   `disabled` button is left unset entirely (not reported as idle) —
//!   `render_button`'s disabled look is its idle colors composited/dimmed
//!   against the ambient backdrop, which this builder cannot see.
//! - A `Card`'s idle fill/border — `WgpuTheme::card_elevated` takes no
//!   class/ancestor input at all.
//! - A `Text` node's font size (not color) — purely a function of
//!   `(variant, resolved_style)` via the same `text_font_size_px` pure
//!   function `render_text` calls; `Text`'s *color* depends on ambient
//!   ancestor foreground, so it's left unset.
//!
//! `TextField` (idle or otherwise), every `hover:`/`active:`/`focus:`
//! override, and `Text`/`TextField` color are a known gap, tracked as a
//! follow-up.

use mikui_layout::{compute_layout, Size as LayoutSize};
use mikui_runtime::snapshot::{KindSnapshot, LayoutBox, ResolvedTheme, Rgba, TreeSnapshot};
use mikui_runtime::AppTree;

use crate::theme::ButtonSize;
use crate::types::Color;
use crate::walker::{map_button_variant, text_font_size_px, WgpuLeafMeasure};

/// Build a [`TreeSnapshot`] of `tree` with every node's computed layout box
/// attached, plus the theme values this module's docs scope — see there for
/// exactly which `NodeKind`s/states.
///
/// `measure` should be the same [`WgpuLeafMeasure`] a real render of `tree`
/// would use (same `theme`, same font ids) so the layout this attaches
/// matches what actually paints. A caller with no live renderer (a
/// fixture-diff test with no opinion on fonts) can build one from
/// `mikui_text::BitmapTextSystem::new()` + `WgpuTheme::default()` with every
/// `slug_font_id*` field `None` — the same combination
/// `crates/wgpu/tests/mikui_layout_interop.rs` already proved headless.
pub fn conformance_snapshot(
    tree: &AppTree,
    viewport: LayoutSize,
    measure: &WgpuLeafMeasure<'_>,
) -> TreeSnapshot {
    let theme = measure.theme;
    let layout = compute_layout(tree, viewport, measure);

    let mut snapshot = TreeSnapshot::of(tree);
    snapshot.for_each_node_mut(&mut |node| {
        if let Some(rect) = layout.get(node.id) {
            node.layout = Some(LayoutBox {
                x: rect.origin.x,
                y: rect.origin.y,
                width: rect.size.width,
                height: rect.size.height,
            });
        }
        match &node.kind {
            // A disabled button's real idle look is dimmed/composited
            // against its ambient backdrop (`render_button`'s `disabled_dim`
            // branch) — this builder tracks no ancestor state, so it leaves
            // a disabled button's theme unset rather than reporting its
            // undimmed colors as if they were what actually paints.
            KindSnapshot::Button {
                variant,
                disabled: false,
                ..
            } => {
                let style = theme.button_style(map_button_variant(*variant), ButtonSize::Default);
                node.theme = Some(ResolvedTheme {
                    fill: Some(to_rgba(style.idle_fill)),
                    border: Some(to_rgba(style.idle_stroke)),
                    text: Some(to_rgba(style.idle_label)),
                    font_size_px: Some(style.label_style.font_size_px),
                });
            }
            KindSnapshot::Card => {
                let style = theme.card_elevated();
                node.theme = Some(ResolvedTheme {
                    fill: Some(to_rgba(style.fill)),
                    border: Some(to_rgba(style.stroke)),
                    text: None,
                    font_size_px: None,
                });
            }
            KindSnapshot::Text { variant, .. } => {
                node.theme = Some(ResolvedTheme {
                    fill: None,
                    border: None,
                    text: None,
                    font_size_px: Some(text_font_size_px(*variant, &node.resolved)),
                });
            }
            _ => {}
        }
    });
    snapshot
}

/// `WgpuTheme`'s own [0,1] `f32` channels, rounded to the nearest byte —
/// not a gamma-correct conversion, just a lossless-enough readout of a
/// theme *token* (not a rendered pixel) for exact-equality diffing (#577).
fn to_rgba(color: Color) -> Rgba {
    let channel = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba {
        r: channel(color.r),
        g: channel(color.g),
        b: channel(color.b),
        a: channel(color.a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Button, Card, Mikui, Text as CoreText, View};
    use mikui_core::headless::{ButtonVariant, TextVariant};
    use mikui_text::BitmapTextSystem;

    use crate::theme::WgpuTheme;

    fn sample_app() -> Mikui {
        Mikui::new().child(
            View::new()
                .class("flex items-center justify-between px-4 h-16")
                .child(CoreText::new("miklabs/ui").variant(TextVariant::Heading2))
                .child(Button::new("GitHub").variant(ButtonVariant::Ghost))
                .child(Button::new("Disabled").disabled(true))
                .child(Card::new().class("p-6")),
        )
    }

    fn headless_measure<'a>(
        theme: &'a WgpuTheme,
        text_system: &'a BitmapTextSystem,
    ) -> WgpuLeafMeasure<'a> {
        WgpuLeafMeasure {
            theme,
            text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 800.0,
        }
    }

    #[test]
    fn conformance_snapshot_attaches_a_layout_box_to_every_non_root_node() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot =
            conformance_snapshot(app.tree(), LayoutSize::new(800.0, 600.0), &measure);

        let mut with_layout = 0;
        let mut total = 0;
        snapshot.for_each_node_mut(&mut |node| {
            total += 1;
            if node.layout.is_some() {
                with_layout += 1;
            }
        });
        // Root + row View + heading Text + 2 Buttons + Card == 6 nodes;
        // `compute_layout` (per `mikui_layout_interop.rs`) produces a rect
        // for every non-root node, so exactly 5 carry a layout box.
        assert_eq!(total, 6);
        assert_eq!(with_layout, 5);
    }

    #[test]
    fn conformance_snapshot_attaches_idle_button_colors_and_font_size() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot =
            conformance_snapshot(app.tree(), LayoutSize::new(800.0, 600.0), &measure);

        let expected = theme.button_style(
            map_button_variant(mikui_runtime::ButtonVariant::Ghost),
            ButtonSize::Default,
        );
        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "GitHub" {
                    found = node.theme;
                }
            }
        });
        let resolved = found.expect("enabled Button node must have theme attached");
        assert_eq!(resolved.fill, Some(to_rgba(expected.idle_fill)));
        assert_eq!(resolved.border, Some(to_rgba(expected.idle_stroke)));
        assert_eq!(resolved.text, Some(to_rgba(expected.idle_label)));
        assert_eq!(
            resolved.font_size_px,
            Some(expected.label_style.font_size_px)
        );
    }

    #[test]
    fn conformance_snapshot_leaves_a_disabled_button_theme_unset() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot =
            conformance_snapshot(app.tree(), LayoutSize::new(800.0, 600.0), &measure);

        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "Disabled" {
                    found = Some(node.theme);
                }
            }
        });
        assert_eq!(
            found.expect("Disabled button node must be visited"),
            None,
            "a disabled button's undimmed idle colors are not what actually paints"
        );
    }

    #[test]
    fn conformance_snapshot_attaches_idle_card_colors() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot =
            conformance_snapshot(app.tree(), LayoutSize::new(800.0, 600.0), &measure);

        let expected = theme.card_elevated();
        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::Card) {
                found = node.theme;
            }
        });
        let resolved = found.expect("Card node must have theme attached");
        assert_eq!(resolved.fill, Some(to_rgba(expected.fill)));
        assert_eq!(resolved.border, Some(to_rgba(expected.stroke)));
        assert_eq!(resolved.text, None);
    }

    #[test]
    fn conformance_snapshot_attaches_text_font_size_but_not_color() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot =
            conformance_snapshot(app.tree(), LayoutSize::new(800.0, 600.0), &measure);

        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::Text { .. }) {
                found = node.theme;
            }
        });
        let resolved = found.expect("Text node must have theme attached");
        assert_eq!(
            resolved.text, None,
            "Text color needs ambient ancestor state this builder lacks"
        );
        assert!(resolved.font_size_px.is_some());
    }

    #[test]
    fn to_rgba_rounds_and_clamps() {
        assert_eq!(
            to_rgba(Color {
                r: 0.0,
                g: 1.0,
                b: 2.0,
                a: -1.0
            }),
            Rgba {
                r: 0,
                g: 255,
                b: 255,
                a: 0
            }
        );
    }
}
